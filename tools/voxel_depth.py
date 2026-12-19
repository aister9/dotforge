"""Relative-depth and camera-normal prepass for registered voxel inputs."""
from pathlib import Path
import hashlib, os
import cv2
import numpy as np
from scipy import ndimage as nd


def normals(z, mask):
    # Camera space uses X right, Y up, Z toward viewer. Extend boundary depths.
    closest = nd.distance_transform_edt(~mask, return_distances=False, return_indices=True)
    y, x = np.gradient(nd.gaussian_filter(z[tuple(closest)], 1.5) * len(z) * .25)
    vec = np.stack([-x, y, np.ones_like(x)], -1)
    return vec / np.linalg.norm(vec, axis=-1, keepdims=True)


def bake(cfg, folder, out, names):
    dest = out/'maps'
    dest.mkdir(exist_ok=True)
    files = [out/(name+'.png') for name in names]
    if 'original' in cfg:
        files.append(folder/cfg['original'])
    model = Path(os.environ.get('DOTFORGE_DEPTH_MODEL',cfg['depth_model']))
    weights = model/'model.safetensors'
    key = hashlib.sha256(str((model, weights.stat().st_mtime_ns)).encode())
    for path in files:
        key.update(path.read_bytes())
    cache = dest/'depth.npz'
    if cache.exists():
        with np.load(cache) as data:
            if str(data['key']) == key.hexdigest():
                return data['maps']
    import torch
    from transformers import AutoImageProcessor, AutoModelForDepthEstimation
    proc = AutoImageProcessor.from_pretrained(model,local_files_only=True)
    net = AutoModelForDepthEstimation.from_pretrained(model,local_files_only=True)
    net.eval().to('cuda' if torch.cuda.is_available() else 'cpu')
    registered, panels = [], []
    for name,path in zip((*names,'original'),files):
        pic = cv2.imread(str(path),-1)
        im = pic[:,:,2::-1].copy()
        if pic.shape[2]==4:
            m = pic[:,:,3]>127
        else:
            r,g,b=im.astype(int).transpose(2,0,1)
            m = (np.minimum(r,b)-g < 52)|(b<102)
        im[~m] = 110
        with torch.inference_mode():
            batch=proc(images=[im,im[:,::-1].copy()],return_tensors='pt').to(net.device)
            pair=net(**batch).predicted_depth.float().cpu().numpy()
        raw = cv2.resize((pair[0]+pair[1,:,::-1])*.5,m.shape[::-1],interpolation=cv2.INTER_CUBIC)
        lo,hi=np.percentile(raw[m],[1,99])
        z = np.clip((raw-lo)/max(hi-lo,1e-6),0,1)
        normal = normals(z,m)
        disp = np.where(m,1+z*65534,0).astype(np.uint16)
        norm = np.uint8(np.rint((normal+1)*127.5))
        norm[~m]=0
        cv2.imwrite(str(dest/(name+'-depth.png')),disp)
        cv2.imwrite(str(dest/(name+'-normal.png')),norm[:,:,::-1])
        panels.append(np.hstack([cv2.resize(a,(352,352),interpolation=cv2.INTER_AREA)
                       for a in [im,np.repeat((disp>>8).astype(np.uint8)[:,:,None],3,2),norm]]))
        if name=='original':
            continue
        spec=cfg['views'][name]
        dx,dy=spec.get('offset',[0,0])
        z=z[tuple(nd.distance_transform_edt(~m,return_distances=False,return_indices=True))]
        maps=np.dstack([z,normal])
        if spec.get('flip_x'):
            maps=maps[:,::-1].copy();maps[:,:,1]*=-1
        if spec.get('flip_y'):
            maps=maps[::-1].copy();maps[:,:,2]*=-1
        maps=cv2.warpAffine(maps,np.float32([[1,0,dx],[0,1,dy]]),(512,512),borderMode=cv2.BORDER_REPLICATE)
        registered.append(maps)
    cv2.imwrite(str(out/'depth-normal.png'),np.vstack([panels[-1],panels[0],panels[1]])[:,:,::-1])
    np.savez_compressed(cache,key=key.hexdigest(),maps=registered)
    return np.array(registered)
