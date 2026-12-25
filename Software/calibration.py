# Use to get calibration paramters for the touch screen IC
# The raw coordinates from the XPT2046 IC need to be converted to screen coordinates to be useful.
# Base on
# https://zbotic.in/touchscreen-calibration-for-tft-resistive-touch-xpt2046-guide/
import numpy as np

sx = np.array([50, 200, 300])
sy = np.array([50, 200, 120])

rx = np.array([300, 892,1300])
ry = np.array([360,1270,770])

u0 = rx[0] - rx[2]
u1 = rx[1] - rx[2];
v0 = ry[0] - ry[2]
v1 = ry[1] - ry[2];

det = u0 * v1 - u1 * v0;
print("det: ", det)
if det > 1_000_000:
	print("Warning: det is > 1_000_000")

p0 = sx[0] - sx[2]
p1 = sx[1] - sx[2];
q0 = sy[0] - sy[2]
q1 = sy[1] - sy[2];

alpha_x = (p0 * v1 - p1 * v0) / det;
beta_x = (u0 * p1 - u1 * p0) / det;
delta_x = sx[2] - alpha_x * rx[2] - beta_x * ry[2];
alpha_y = (q0 * v1 - q1 * v0) / det;
beta_y = (u0 * q1 - u1 * q0) / det;
delta_y = sy[2] - alpha_y * rx[2] - beta_y * ry[2];

print("Callibration Parameters for Landscaped Flipped Orientation")
print("alpha_x = ", alpha_x)
print("beta_x = ", beta_x)
print("delta_x = ", delta_x)
print("alpha_y = ", alpha_y)
print("beta_y = ", beta_y)
print("delta_y = ", delta_y)
