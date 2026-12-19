"""Run from repository root with the configured interpreter."""
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
import numpy as np
from voxel_cycle import carve, paint, save_vox, read_vox, mesh

class BakeTest(unittest.TestCase):
    def test_cube(self):
        masks=np.zeros((6,16,16),bool)
        masks[:,4:12,4:12]=True
        colors=np.zeros((6,16,16,3),np.uint8)
        colors[:3,:,:,0]=255
        colors[3:,:,:,2]=255
        cfg=dict(size=16,colors=2)
        v=carve(cfg,colors,masks)
        self.assertEqual(v.sum(),8**3)
        grid,pal=paint(v,colors,masks,cfg)
        with TemporaryDirectory() as tmp:
            dest=Path(tmp)/'test.vox'
            save_vox(dest,grid,pal)
            check,p=read_vox(dest)
            np.testing.assert_array_equal(check,grid)
            np.testing.assert_array_equal(p[:3],pal)
            self.assertEqual(mesh(check,p,dest.with_suffix('.glb')),6*8*8*2)
        for i in range(6):
            modified=masks.copy()
            modified[i,4,:]=False
            self.assertEqual(carve(cfg,colors,modified).sum(),7*8*8)

    def test_empty(self):
        with self.assertRaises(ValueError):
            carve(dict(size=8),None,np.zeros((6,8,8),bool))

if __name__=='__main__':
    unittest.main()
