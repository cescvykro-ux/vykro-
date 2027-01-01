# Vykro Graphics and Motion Status

## Implemented and tested

- Linear, ease-in, ease-out, ease-in-out, and cubic-bezier easing.
- Ordered keyframe tween interpolation.
- Timeline sampling with clamping.
- Spring position/velocity stepping and settlement detection.
- 2D vectors and vector arithmetic.
- 2D translation, scale, and rotation transforms.
- Move, line, quadratic, cubic, and close path commands.
- Transforming complete paths.

These are deterministic CPU-only foundations.

## Experimental

The APIs are available in the Rust runtime crate. Vykro source syntax and all backends do not yet
expose these APIs as language modules.

## Planned

- Canvas rendering.
- GPU compositor.
- WebGPU, Vulkan, Metal, and Direct3D backends.
- UI layout and declarative components.
- Gestures and scroll-linked animation.
- Shared-element transitions.
- Particle and shader systems.
- Scene graph and 3D rendering.
- Media playback and processing.
