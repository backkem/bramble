// The landscape, once for each size: triangles in their own colours. A round thing is a square whose
// fragments know where in it they are; a triangle's are all in its middle.

struct Corner {
  @location(0) place: vec2f,
  @location(1) within: vec2f,
  @location(2) soft: f32,
  @location(3) colour: vec4f,
}

struct Fragment {
  @builtin(position) place: vec4f,
  @location(0) within: vec2f,
  @location(1) @interpolate(flat) soft: f32,
  @location(2) colour: vec4f,
}

@vertex fn vertex(corner: Corner) -> Fragment {
  return Fragment(vec4f(corner.place, 0.0, 1.0), corner.within, corner.soft, corner.colour);
}

@fragment fn fragment(in: Fragment) -> @location(0) vec4f {
  let out = length(in.within);
  let edge = clamp((1.0 - out) / max(fwidth(out), 1e-4) + 0.5, 0.0, 1.0);
  let near = clamp(1.0 - out, 0.0, 1.0);
  let alpha = in.colour.a * select(edge, near * near, in.soft > 0.5);
  // The evening's colours lie closer to each other than a screen's: a grain finer than the eye sees keeps
  // their bands from showing.
  let grain = fract(52.9829189 * fract(dot(in.place.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
  return vec4f((in.colour.rgb + grain / 255.0) * alpha, alpha);
}
