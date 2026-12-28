// Every shape is a line with round ends, in a quad around it whose fragments measure how far they are from its
// edge. Lengths are the canvas's pixels, so an edge is one pixel soft at any size.

@group(0) @binding(0) var<uniform> canvas: vec4f; // its size

struct Shape {
  @location(0) ends: vec4f,   // from, to
  @location(1) radius: f32,
  @location(2) base: vec4f,
  @location(3) light: vec4f,
  @location(4) shade: vec4f,
}

struct Fragment {
  @builtin(position) place: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) ends: vec4f,
  @location(2) @interpolate(flat) radius: f32,
  @location(3) @interpolate(flat) base: vec4f,
  @location(4) @interpolate(flat) light: vec4f,
  @location(5) @interpolate(flat) shade: vec4f,
}

@vertex fn vertex(@builtin(vertex_index) corner: u32, shape: Shape) -> Fragment {
  let reach = shape.radius + 1.5;
  let low = min(shape.ends.xy, shape.ends.zw) - reach;
  let high = max(shape.ends.xy, shape.ends.zw) + reach;
  let at = mix(low, high, vec2f(f32(corner & 1u), f32(corner >> 1u)));
  var out: Fragment;
  out.place = vec4f(at.x / canvas.x * 2.0 - 1.0, 1.0 - at.y / canvas.y * 2.0, 0.0, 1.0);
  out.at = at;
  out.ends = shape.ends;
  out.radius = shape.radius;
  out.base = shape.base;
  out.light = shape.light;
  out.shade = shape.shade;
  return out;
}

@fragment fn fragment(in: Fragment) -> @location(0) vec4f {
  let way = in.ends.zw - in.ends.xy;
  let from_start = in.at - in.ends.xy;
  let along = clamp(dot(from_start, way) / max(dot(way, way), 1e-4), 0.0, 1.0);
  let out_from = from_start - way * along;
  let cover = clamp(0.5 - (length(out_from) - in.radius), 0.0, 1.0);
  // Lit from above on the left, as the bramble's stem is.
  let lit = dot(out_from / max(in.radius, 0.5), vec2f(-0.3, -0.95));
  var colour = mix(in.base, in.light, smoothstep(0.35, 1.0, lit) * 0.7);
  colour = mix(colour, in.shade, smoothstep(0.1, 1.0, -lit) * 0.8);
  let alpha = colour.a * cover;
  return vec4f(colour.rgb * alpha, alpha);
}
