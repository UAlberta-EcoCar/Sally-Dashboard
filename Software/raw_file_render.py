# Python / NumPy
import numpy as np
px = np.fromfile("cat_pic.raw", dtype="<u2").reshape(320, 414)
print(px.shape)
print(px)
