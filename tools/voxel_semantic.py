"""Open-vocabulary detection followed by SAM 2 instance masks. No box hints."""
import hashlib,json,os
from pathlib import Path
import cv2
import numpy as np
from scipy import ndimage as nd


def segment(cfg,folder,out,names):
    spec=cfg['semantic']
    root=Path(os.environ.get('DOTFORGE_SEG_MODELS',spec['models']))
    prompts=spec['classes']
    files=[folder/cfg['original']]+[out/(n+'.png') for n in names]
    key=hashlib.sha256(json.dumps(prompts).encode())
    for p in files:
        key.update(p.read_bytes())
    for name in ('dino','sam'):
        key.update(str((root/name/'model.safetensors').stat().st_mtime_ns).encode())
    dest=out/'segments'
    dest.mkdir(exist_ok=True)
    cache=dest/'instances.npz'
    if cache.exists():
        with np.load(cache) as data:
            if str(data['key'])==key.hexdigest():
                return data['masks'],data['scores']
    import torch
    from transformers import GroundingDinoForObjectDetection,GroundingDinoProcessor,Sam2Model,Sam2Processor
    from PIL import Image
    device='cuda' if torch.cuda.is_available() else 'cpu'
    opt=dict(local_files_only=True,use_safetensors=True)
    model=GroundingDinoForObjectDetection.from_pretrained(root/'dino',disable_custom_kernels=True,**opt).eval().to(device)
    dp=GroundingDinoProcessor.from_pretrained(root/'dino',local_files_only=True)
    sam=Sam2Model.from_pretrained(root/'sam',**opt).eval().to(device)
    sp=Sam2Processor.from_pretrained(root/'sam',local_files_only=True)
    results=[];conf=[];log={}
    with torch.inference_mode():
        for path,name in zip(files,('original',*names)):
            pic=cv2.imread(str(path),-1)
            img=pic[:,:,2::-1].copy()
            if pic.shape[2]==4:
                fg=pic[:,:,3]>127
            else:
                r,g,b=img.astype(int).transpose(2,0,1)
                fg=(np.minimum(r,b)-g<52)|(b<102)
            img[~fg]=128
            img=Image.fromarray(cv2.resize(img,(768,768),interpolation=cv2.INTER_CUBIC))
            boxes=[];scores=[]
            for prompt in prompts.values():
                inputs=dp(images=img,text=prompt+'.',return_tensors='pt').to(device)
                pred=model(**inputs)
                score=pred.logits[0].sigmoid().amax(-1)
                idx=score.argmax()
                x,y,w,h=pred.pred_boxes[0,idx].cpu().tolist()
                boxes.append((np.clip([x-w/2,y-h/2,x+w/2,y+h/2],0,1)*768).tolist())
                scores.append(round(float(score[idx]),4))
            data=sp(images=img,input_boxes=[boxes],return_tensors='pt').to(device)
            masks=sam(**data,multimask_output=False).pred_masks.cpu()
            masks=sp.post_process_masks(masks,[[512,512]])[0].reshape(-1,512,512).numpy()
            masks=masks.astype(bool)&(cv2.resize(fg.astype('uint8'),(512,512))>0)
            results.append(masks);conf.append(scores)
            log[name]={k:dict(score=s,box=b,area=int(mask.sum())) for k,s,b,mask in zip(prompts,scores,boxes,masks)}
            print(name,[(k,v['score'],v['area']) for k,v in log[name].items()],flush=True)
    (dest/'detections.json').write_text(json.dumps(log,indent=2))
    np.savez_compressed(cache,key=key.hexdigest(),masks=results,scores=conf)
    return np.array(results),np.array(conf)


# IDs 1..5 are the common export layers. Finer labels stay distinct during fusion.
NAMES=('void','torso','mantle','hair','gauntlet','bare','helmet','skirt','boots','sword')
DISPLAY=np.uint8([[21,24,32],[70,124,158],[164,41,66],[255,110,48],[241,187,73],
                  [87,219,182],[180,125,248],[195,207,227],[93,110,228],[255,245,160]])


def principal(mask):
    cc,num=nd.label(mask,np.ones((3,3)))
    if num==0:return mask
    return cc==(1+np.bincount(cc.ravel())[1:].argmax())


def classify(pic,fg,instances,head_scale,depth,plan=False):
    y,x=np.indices(fg.shape)
    total=fg.sum()
    def candidate(key,limit):
        a=instances[key]&fg
        return a if a.sum()<total*limit else np.zeros_like(fg)
    helmet=candidate('helmet',.1)
    skirt=candidate('skirt',.52)
    sword=candidate('sword',.11)
    arm=candidate('gauntlet',.13)
    hand=candidate('bare',.055)
    if (hand&arm).sum()>.3*hand.sum():hand[:]=False
    boots=candidate('boots',.2)
    # Treat whole-character detector returns as abstentions.
    red=(candidate('mantle',.96)|candidate('hair',.96))&~skirt
    r,g,b=pic.astype(float).transpose(2,0,1)
    warm=nd.gaussian_filter((r-g*1.45-b*.25),3)
    red &= nd.gaussian_filter((warm>14).astype(float),5)>.23
    labels=fg.astype('uint8')
    labels[skirt]=7
    labels[boots]=8
    labels[red]=2
    if not plan:
        headbottom=np.where(helmet)[0].max() if helmet.any() else np.where(fg)[0].min()+head_scale
        # Use the automatically detected head scale, local chroma, silhouettes and depth
        # rather than frame-relative boxes for the boundary between overlapping red masks.
        if red.any():
            strength=nd.gaussian_filter(warm,6)
            score=(headbottom-y)/head_scale+.42+(strength-np.median(strength[red]))/175
            score-=.35*(depth-nd.gaussian_filter(depth,20))
            hair=principal((score>0)&red)
            labels[hair]=3
    labels[arm]=4
    labels[sword]=9
    labels[hand]=5
    labels[helmet]=6
    if not plan:
        if np.any(skirt):
            hem=np.percentile(np.where(skirt)[0],99.5)
            labels[fg&(y>hem)&~sword&~arm]=8
        if np.any(sword):
            # Merge wrist and blade proposals until the thin, isolated blade begins.
            combined=sword|arm
            width=combined.sum(axis=1)
            upper=nd.gaussian_filter1d(width.astype(float),1.6)
            narrow=(upper<np.percentile(width[width>0],80)*.62)&(width>0)

            wide=np.flatnonzero(~narrow&(width>0))
            if len(wide):
                labels[combined&(y<=wide.max())]=4
                labels[combined&(y>wide.max())]=9
    # Consolidate small unlabeled fragments inside a garment.
    parts,num=nd.label(labels==1)
    if num:
        size=np.bincount(parts.ravel())
        small=(labels==1)&(size[parts]<total*.003)
        if np.any(labels>1):
            idx=nd.distance_transform_edt(labels<=1,return_distances=False,return_indices=True)
            labels[small]=labels[tuple(idx[:,small])]
    labels[~fg]=0
    return labels


def extract(cfg,folder,out,names,imgs,m,maps):
    masks,scores=segment(cfg,folder,out,names)
    prompt=list(cfg['semantic']['classes'])
    n=cfg['size']
    raw=cv2.imread(str(folder/cfg['original']))[:,:,::-1]
    r,g,b=raw.astype(np.int16).transpose(2,0,1)
    mask=(np.minimum(r,b)-g<52)|(b<102)
    orig=cv2.resize(raw,(n,n),interpolation=cv2.INTER_AREA)
    mask=cv2.resize(mask.astype('uint8'),(n,n))>0
    sizes=[]
    for head in masks[:5,prompt.index('helmet')]:
        if 0<head.sum()<.06*head.size:
            sizes.append(np.ptp(np.where(head)[0])*n/512)
    if not sizes:raise ValueError('helmet class missing in all upright views')
    stack=[]
    for i,key in enumerate(('original',*names)):
        settings=cfg['views'].get(key,{})
        instances={}
        for label,layer,score in zip(prompt,masks[i],scores[i]):
            if settings.get('flip_x'):layer=layer[:,::-1]
            if settings.get('flip_y'):layer=layer[::-1]
            layer=cv2.resize(layer.astype('uint8'),(n,n),interpolation=cv2.INTER_AREA)
            instances[label]=(layer>0)&(score>.22)
        if i==0:
            picture,fg=orig,mask
            z=cv2.imread(str(out/'maps/original-depth.png'),-1)/65535.
        else:
            picture,fg=imgs[i-1],m[i-1]
            z=maps[i-1,:,:,0]
        labels=classify(picture,fg,instances,np.median(sizes),cv2.resize(z,(n,n)),i>=5)
        stack.append(labels)
        cv2.imwrite(str(out/'segments'/(key+'.png')),labels)
    np.savez_compressed(out/'segments/classes.npz',ids=stack,names=NAMES)
    tiles=[np.hstack([pic,DISPLAY[s]]) for pic,s in zip([np.where(mask[:,:,None],orig,0),*np.where(m[:,:,:,None],imgs,0)],stack)]
    cv2.imwrite(str(out/'classes.png'),np.vstack(tiles[:5])[:,:,::-1])
    return orig,np.array(stack)


def row_geometry(mask):
    if not mask.any():raise ValueError('missing silhouette for row fit')
    y=np.flatnonzero(mask.any(1))
    n=len(mask)
    left=mask.argmax(1)[y]
    right=n-1-mask[:,::-1].argmax(1)[y]
    return tuple(nd.gaussian_filter1d(np.interp(np.arange(n),y,z),max(.6,n/160)) for z in ((right+left)/2,(right-left+1)/2))


def connect(vol,limit,minimum=4):
    """Keep the dominant volume and join nearby fragments by face-adjacent paths."""
    cc,num=nd.label(vol)
    if not num:raise ValueError('empty semantic solid')
    sizes=np.bincount(cc.ravel());sizes[0]=0
    result=cc==sizes.argmax()
    if num==1:return result
    from scipy.spatial import cKDTree
    surface=np.argwhere(result&~nd.binary_erosion(result))
    tree=cKDTree(surface)
    for k,box in enumerate(nd.find_objects(cc),1):
        if k==sizes.argmax() or sizes[k]<minimum:continue
        pts=np.argwhere(cc[box]==k)+[s.start for s in box]
        dist,idx=tree.query(pts)
        j=dist.argmin()
        if dist[j]>limit:continue
        result[tuple(pts.T)]=True
        p=pts[j].copy()
        for q in np.linspace(p,surface[idx[j]],int(dist[j])+3).round().astype(int):
            for axis in range(3):
                p[axis]=q[axis];result[tuple(p)]=True
    return result


def reconstruct(cfg,ids,maps):
    """Infer axis, radii and attachments from segmented silhouettes, not stored sections."""
    from voxel_drape import relief,sweep
    n=cfg['size']
    src,front,back,profile,other,top,bottom=ids
    for view,required in [(src,[5,6]),(front,[2,3,4,5,6,7,8,9]),(profile,[6]),(other,[3,6])]:
        for k in required:
            if not np.any(view==k):
                raise ValueError('missing semantic landmark: '+NAMES[k])
    y,x=np.indices(front.shape)
    axis=np.median(x[front==6])
    head=np.ptp(y[front==6])+1
    shoulder=np.min(y[front==4])
    hip=np.percentile(y[front==7],4)
    toe=np.percentile(y[front==8],95)
    depth0=np.median([np.median(x[principal(p==6)]) for p in [profile,other]])
    delta=relief(maps,n)*(n/512)
    # Estimate relative garment thickness and arm length from the input illustration.
    src_height=np.ptp(y[src>0])
    ratio=np.ptp(y[front>0])/src_height
    arm_radius=np.percentile(nd.distance_transform_edt(src==5)[src==5],90)*ratio
    dome=np.percentile(nd.distance_transform_edt(src==6)[src==6],98)*ratio
    torso=np.isin(front,[1,6,7,8])
    torso=nd.binary_closing(torso,iterations=max(1,round(head*.08)))&(front!=0)
    torso=principal(torso)
    # Complete short occlusions at the collar, where cloak and hair cross the spine.
    neck=(abs(x-axis)<head*.25)&(y>=np.median(y[front==6]))&(y<hip)
    torso|=neck|(front==6)|(front==8)
    collar=(y>=shoulder)&(y<hip)&(abs(x-axis)<head*.39)
    torso|=collar&(front>0)
    mid,rad=row_geometry(torso)
    mid_s,rad_s=row_geometry(np.isin(other,[1,7,8]))
    # Estimate the depth extent from the opposing side and top/bottom silhouettes.
    footprint=row_geometry(((top>0)&(bottom>0)).T)[1]
    line=np.arange(n)
    hem=np.percentile(y[front==7],97)
    growth=np.clip((line-hip)/(hem-hip),0,1)
    depth_mid=depth0+growth*nd.gaussian_filter1d(np.clip(mid_s-depth0,0,.74*head),head*.25)
    dr=nd.gaussian_filter1d(np.maximum(rad_s*.82,rad*.89),head*.14)
    dr=np.clip(dr,head*.37,head*1.48)
    dr[line<shoulder]=np.clip(dome*1.65,.33*head,.48*head)
    foot=np.clip((line-hem)/(toe-hem),0,1)
    depth_mid=(1-foot)*depth_mid+foot*(depth0-head*.26)
    D=np.arange(n)
    labels=np.zeros((n,n,n),np.uint8)
    def solid(mask,center,radius):
        a,b=np.where(mask)
        vol=np.zeros_like(labels,bool)
        vol[a,b]=np.abs(D-center[a,b,None])<=np.maximum(.85,radius[a,b,None])
        return vol
    norm=(x-mid[:,None])/np.maximum(1,rad[:,None])
    center=depth_mid[:,None]+.48*(delta[1]-delta[0])
    radius=dr[:,None]*np.sqrt(np.maximum(.045,1-norm**2))
    radius=np.minimum(radius,footprint[None,:]*.9+head*.28)
    radius+=.44*(delta[0]+delta[1])+.095*(delta[4]+delta[5])
    inner=nd.distance_transform_edt(torso)
    radius=np.minimum(radius,inner*2.2+head*.19)
    # Taper the projecting shoulder guard outside the neck-to-arm span.
    half_span=abs(axis-np.median(x[(front==4)&(y<shoulder+head*.4)]))
    guard=(abs(x-axis)>half_span*.74)&(y>=shoulder)&(y<hip)
    radius=np.where(guard,np.minimum(radius,inner*1.1+head*.08),radius)
    radius=np.where(front==8,inner*1.4+head*(.09+.21*foot[:,None]),radius)
    body=solid(torso,center,radius)
    body=connect(body,head*.55)
    labels[body]=1
    # Fit the arm holding the blade to the side profile of the same assembly.
    weapon=np.isin(front,[4,9])
    arm_mid,_=row_geometry(weapon)
    depth_arm,_=row_geometry(np.isin(profile,[4,9]))
    opposite,_=row_geometry(np.isin(other,[4,9]))
    depth_arm+=.14*nd.median_filter(opposite-depth_arm,9)
    sword_y=np.min(y[front==9])
    weight=np.clip((line-shoulder)/max(sword_y-shoulder,1),0,1)
    reach=(1-weight)*depth0+weight*depth_arm[min(sword_y,n-1)]
    depth_arm=np.where(line<sword_y,reach,depth_arm)
    depth_arm=nd.gaussian_filter1d(depth_arm,1.6)
    weapon_radius=nd.distance_transform_edt(weapon)*1.32+1.35
    weapon_radius=np.where(front==9,np.minimum(weapon_radius,1.7),weapon_radius)
    weapon_vol=solid(weapon,depth_arm[:,None]+delta[0]*.18,weapon_radius)
    weapon_vol=connect(weapon_vol,head*.45)
    # Complete the occluded upper arm from the detected hand toward the shoulder.
    bare=principal(front==5)
    hy,hx=np.where(bare)
    start=hy.min()
    shoulder_x=axis+(axis-arm_mid[shoulder])
    end_x=np.median(hx[hy==start])
    fore_depth=depth0-head*.54
    skin=solid(bare,fore_depth+np.clip((start-y)*.22,-head*.33,0),nd.distance_transform_edt(bare)+.7)
    def tube(layer,p,q,r1,r2):
        sweep(layer,np.linspace([*p,r1],[*q,r2],n),1)
    tube(skin,(shoulder_x,shoulder+head*.18,depth0),(end_x,start+2,fore_depth),arm_radius*1.9,arm_radius)
    # Bridge each shoulder to the nearest actual body voxel at that joint.
    def anchor(layer,root,r):
        def near(v):
            pts=np.argwhere(v)[:,[1,0,2]]
            return pts[np.argmin(((pts-root)**2).sum(1))]+.5
        a,b=near(layer),near(body)
        if np.linalg.norm(a-b)>head:raise ValueError('unreliable inferred attachment')
        tube(layer,a,b,r,r)
        layer&=~body
        return connect(layer,head*.16)
    weapon_vol=anchor(weapon_vol,[arm_mid[shoulder],shoulder+head*.25,depth0],head*.13)
    skin=anchor(skin,[shoulder_x,shoulder+head*.22,depth0],head*.12)
    labels[weapon_vol]=4
    labels[skin]=5
    # A two-sided cloth sheet follows the rear silhouette across the back.
    cape=principal(nd.binary_closing((front==2)|(back==2),iterations=2))
    # Continue cloth under overlapping locks only above observed fabric.
    under=nd.distance_transform_edt(~cape)
    span=np.clip((x-axis)/head,0,1)
    cape|=(under<head*.37*span)&(front==3)&(back==3)
    cape&=y>=shoulder
    backstop=np.where(body.any(2),n-body[:,:,::-1].argmax(2),0)
    outer=nd.gaussian_filter(nd.maximum_filter(backstop,5).astype(float),2)
    profile_end=np.percentile(x[(other==2)|(profile==2)],99)
    flow=(profile_end-depth0)/max(1,np.max(x[cape])-axis)
    sheet=depth0+head*.42+flow*.72*(x-axis)+.145*(y-shoulder)
    sheet+=.8*(delta[1]-delta[0])+3*np.sin((x-y*.53)/head*5)
    sheet=nd.gaussian_filter(np.maximum(outer+head*.14,sheet),1.55)
    thickness=head*.09+nd.distance_transform_edt(cape)*.049
    cape_vol=solid(cape,sheet,thickness)
    # Wrap cloth around the obscured upper arm, tapering to the exposed elbow.
    t=np.clip((y-shoulder)/(start-shoulder),0,1)
    cx=shoulder_x+(end_x-shoulder_x)*t
    cz=depth0+(fore_depth-depth0)*t
    edge=(x-cx)/(arm_radius*(3.5-1.65*t))
    wrap=(abs(edge)<1)&(y>=shoulder)&(y<start+head*.11)
    extent=arm_radius*(3.4-1.55*t)*np.sqrt(np.maximum(.1,1-edge**2))
    cape_vol|=solid(wrap,cz,extent)
    ridge=np.clip(1-((t-.18)/.35)**2-edge**2,0,1)
    cape_vol|=solid(wrap&(ridge>0),cz+ridge*(sheet-cz)*.56,extent+ridge*abs(sheet-cz)*.56)
    cape_vol&=~nd.binary_dilation(labels>0,iterations=2)
    cape_vol=connect(cape_vol,head*.38)
    cape_vol=anchor(cape_vol,[axis,shoulder+head*.32,depth0+head*.53],head*.16)
    labels[cape_vol&(labels==0)]=2
    # Hair roots stay at the detected helmet. Taper volume at strand edges.
    hair=principal(front==3)
    root_y=np.median(y[front==6])
    hair_end=np.percentile(x[other==3],99)
    slope=(hair_end-depth0)/max(1,np.max(x[hair])-axis)
    hair_depth=depth0+head*.33+slope*(x-axis)+.27*(y-root_y)-delta[0]*.72
    hair_depth+=.2*head*span
    hair_r=np.minimum(head*.47,nd.distance_transform_edt(hair)*1.04+1.1)
    # Preserve fine tips by routing the hair behind the cloth at crossings.
    behind=nd.maximum_filter(np.where(cape,sheet+thickness,0),5)
    hair_depth=np.maximum(hair_depth,nd.gaussian_filter(behind,1.25)+hair_r+3)
    hair_vol=solid(hair,hair_depth,hair_r*1.28)
    hair_vol&=~nd.binary_dilation(labels==2,iterations=2)
    hair_vol=anchor(connect(hair_vol,head*.28),[axis,root_y,depth0+head*.25],head*.19)
    labels[(labels==0)&hair_vol]=3
    return labels

def semantic_paint(cfg,labels,ids,imgs,original):
    from scipy.spatial import cKDTree
    h,x,d=np.nonzero(labels)
    kinds=labels[h,x,d]
    z,u,w=np.array(np.gradient(nd.gaussian_filter((labels>0).astype(np.float32),1.35)))[:,h,x,d]
    weights=np.maximum(np.array([w,-w,u,-u,z,-z]),0)**2
    weights[2:]*=.53
    weights[0]+=.008*(d==(labels>0).argmax(2)[h,x])
    weights[1]+=.008*(d==len(labels)-1-(labels[:,:,::-1]>0).argmax(2)[h,x])
    weights[0]+=np.where(w>=0,.001,.00002)
    weights[1]+=np.where(w<0,.0008,0)
    target=np.zeros((len(h),3))
    mass=np.zeros(len(h))
    # Reject every sample belonging to a different assembly, even if nearer in that view.
    group=np.array([0,1,2,3,4,5,1,1,1,4])[ids]
    for view,(a,b) in enumerate([(h,x),(h,x),(h,d),(h,d),(d,x),(d,x)]):
        for k in range(1,6):
            match=group[view+1]==k
            if not match.any():continue
            sel=kinds==k
            distance,nn=nd.distance_transform_edt(~match,return_indices=True)
            i,j=a[sel],b[sel]
            wt=weights[view,sel]*np.exp(-distance[i,j]/(len(labels)*.025))
            if view==0:wt+=1e-7
            target[sel]+=imgs[view][tuple(nn[:,i,j])]*wt[:,None]
            mass[sel]+=wt
    if not mass.all():raise ValueError('unmatched semantic surface')
    target/=mass[:,None]
    # Original painting contributes palette and robust class-specific color statistics.
    for k in range(1,6):
        src=original[group[0]==k]
        ref=imgs[0][group[1]==k]
        if len(src) and len(ref):
            target[kinds==k]+=np.clip(np.median(src,axis=0)-np.median(ref,axis=0),-22,22)*.4
    samples=np.concatenate([original[group[0]>0],original[group[0]>0],imgs[group[1:]>0]]).astype(np.float32)
    cv2.setRNGSeed(8)
    _,_,p=cv2.kmeans(samples[::3].copy(),cfg['colors'],None,(3,32,.1),1,cv2.KMEANS_PP_CENTERS)
    p=np.uint8(np.round(p))
    volume=np.zeros_like(labels)
    volume[h,x,d]=cKDTree(p).query(target)[1]+1
    return np.ascontiguousarray(volume[::-1].transpose(1,2,0)),np.vstack([np.zeros((1,3),np.uint8),p])
