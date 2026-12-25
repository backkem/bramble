// Every shape is a quad around it, whose fragments measure how far they are from its edge. Lengths are
// the canvas's pixels, so an edge is one pixel soft at any size.

@group(0) @binding(0) var<uniform> canvas: vec4f; // its size

struct Shape {
  @location(0) ends: vec4f,   // from, to
  @location(1) more: vec4f,   // radius at `from`, radius at `to`, gloss, kind
  @location(2) base: vec4f,
  @location(3) light: vec4f,
  @location(4) shade: vec4f,
}

struct Fragment {
  @builtin(position) place: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) ends: vec4f,
  @location(2) @interpolate(flat) more: vec4f,
  @location(3) @interpolate(flat) base: vec4f,
  @location(4) @interpolate(flat) light: vec4f,
  @location(5) @interpolate(flat) shade: vec4f,
}

const ROUND = 0u;  // a stem, a drop: round, lit from above on the left
const FLAT = 1u;   // the same outline in one colour
const LEAF = 2u;
const ARC = 3u;    // a quarter of a ring, or a whole one
const GLOW = 4u;   // light around a line, fading out

@vertex fn vertex(@builtin(vertex_index) corner: u32, shape: Shape) -> Fragment {
  let reach = max(shape.more.x, shape.more.y) + 1.5;
  let low = min(shape.ends.xy, shape.ends.zw) - reach;
  let high = max(shape.ends.xy, shape.ends.zw) + reach;
  let at = mix(low, high, vec2f(f32(corner & 1u), f32(corner >> 1u)));
  var out: Fragment;
  out.place = vec4f(at.x / canvas.x * 2.0 - 1.0, 1.0 - at.y / canvas.y * 2.0, 0.0, 1.0);
  out.at = at;
  out.ends = shape.ends;
  out.more = shape.more;
  out.base = shape.base;
  out.light = shape.light;
  out.shade = shape.shade;
  return out;
}

fn over(colour: vec4f, cover: f32) -> vec4f {
  let alpha = colour.a * clamp(cover, 0.0, 1.0);
  return vec4f(colour.rgb * alpha, alpha);
}

@fragment fn fragment(in: Fragment) -> @location(0) vec4f {
  let kind = u32(in.more.w);
  let from_start = in.at - in.ends.xy;
  let way = in.ends.zw - in.ends.xy;
  let long = max(dot(way, way), 1e-4);
  let along = dot(from_start, way) / long;

  if (kind == LEAF) {
    let length = sqrt(long);
    let across = (way.x * from_start.y - way.y * from_start.x) / length;
    let t = clamp(along, 0.0, 1.0);
    // Widest before the middle, pointed at the end, its edge toothed.
    let tooth = 1.0 - 0.16 * fract(t * 6.0) * step(0.12, t);
    let wide = in.more.x * sin(3.1416 * pow(t, 0.72)) * tooth;
    let beyond = (abs(along - 0.5) - 0.5) * length;
    let edge = max(abs(across) - wide, beyond);
    let vein = abs(across) - 0.05 * in.more.x;
    let side = abs(fract(t * 5.0 - abs(across) / in.more.x * 0.9) - 0.5) * 2.0;
    var colour = mix(in.base, in.shade, clamp(across * 0.7 + 0.5, 0.0, 1.0) * 0.55);
    colour = mix(colour, in.light, 0.22 * smoothstep(0.82, 1.0, side));
    colour = mix(colour, in.light, 0.7 * clamp(0.5 - vein, 0.0, 1.0));
    return over(colour, 0.5 - edge);
  }
  if (kind == ARC) {
    let out_of_it = any(from_start * way < vec2f(0.0));
    let ring = abs(length(from_start) - in.more.x) - in.more.y;
    return over(in.base, select(0.5 - ring, 0.0, out_of_it));
  }

  let t = clamp(along, 0.0, 1.0);
  let radius = mix(in.more.x, in.more.y, t);
  let from_line = from_start - way * t;
  let distance = length(from_line);
  if (kind == GLOW) {
    let near = 1.0 - clamp(distance / radius, 0.0, 1.0);
    return over(in.base, near * near);
  }
  let cover = 0.5 - (distance - radius);
  if (kind == FLAT) {
    return over(in.base, cover);
  }
  // A stem is lit across and not at its ends, or its pieces would show.
  let line = way / sqrt(long);
  let across = vec2f(-line.y, line.x);
  let out_from = select(from_line, across * dot(from_line, across), long > 1e-3) / max(radius, 0.5);
  let lit = dot(out_from, vec2f(-0.53, -0.85));
  var colour = mix(in.base, in.light, smoothstep(0.1, 0.95, lit) * 0.85);
  colour = mix(colour, in.shade, smoothstep(0.0, 1.0, -lit));
  let spot = length(out_from - vec2f(-0.3, -0.42)) * radius - 0.2 * radius;
  colour = mix(colour, vec4f(1.0), in.more.z * clamp(0.5 - spot, 0.0, 1.0));
  return over(colour, cover);
}
