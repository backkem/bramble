// A picture: the landscape as it was drawn once, its water moving, and the lights over it.

struct Scene {
  size: vec2f,
  horizon: f32,  // where the lake begins, in pixels
  unit: f32,     // the meadow's own length
  time: f32,
  moon: f32,     // where across it stands
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var land: texture_2d<f32>;  // its alpha: 0 where there is water

// The landscape.

@vertex fn ground(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4f {
  return vec4f(f32(corner & 1u) * 4.0 - 1.0, f32(corner >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn land_at(place: vec2f) -> vec4f {
  let most = vec2i(textureDimensions(land)) - 1;
  return textureLoad(land, clamp(vec2i(place), vec2i(0), most), 0);
}

@fragment fn ground_colour(@builtin(position) place: vec4f) -> @location(0) vec4f {
  let still = land_at(place.xy);
  let water = 1.0 - still.a;
  if (water <= 0.0) {
    return vec4f(still.rgb, 1.0);
  }
  // Small waves, wider and slower the nearer they are.
  let down = (place.y - scene.horizon) / scene.unit;
  let across = place.x / scene.unit;
  let row = down * 190.0 / (0.35 + 3.0 * down);
  let sway = sin(row + scene.time * 1.3) + 0.6 * sin(row * 1.7 - scene.time * 0.9 + across * 9.0);
  let moved = land_at(place.xy + vec2f(sway * scene.unit * (0.001 + 0.011 * down), 0.0));
  var colour = mix(moved.rgb, still.rgb, moved.a);
  // The moon's way over the lake, broken by them.
  let wide = 0.022 + 0.24 * down;
  let off = (place.x - scene.moon) / scene.unit + sway * 0.012 * (0.3 + 4.0 * down);
  let lit = exp(-off * off / (wide * wide));
  let glint = pow(0.5 + 0.5 * sin(row * 1.3 + across * 31.0 + scene.time * 1.1), 6.0)
    * (0.5 + 0.5 * sin(across * 47.0 - scene.time * 0.8 + row * 0.7));
  colour += vec3f(1.0, 0.76, 0.5) * lit * (0.07 + 0.5 * glint) * exp(-6.0 * down);
  return vec4f(mix(still.rgb, colour, water), 1.0);
}

// The lights: for each the light itself, then the same in the water.

struct Light {
  @location(0) ends: vec4f,  // where it is, and where it was a moment ago
  @location(1) more: vec4f,  // its reach, how bright it is, how near, its tint
}

struct Fragment {
  @builtin(position) place: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) ends: vec4f,
  @location(2) @interpolate(flat) inner: vec4f,  // colour, reach
  @location(3) @interpolate(flat) outer: vec4f,  // colour, brightness
  @location(4) @interpolate(flat) mirrored: f32,
}

const INNER = array(vec3f(1.0, 0.95, 0.60), vec3f(1.0, 0.86, 0.50), vec3f(0.70, 0.86, 1.0), vec3f(1.0, 0.76, 0.88), vec3f(0.0));
const OUTER = array(vec3f(1.0, 0.72, 0.20), vec3f(1.0, 0.47, 0.10), vec3f(0.28, 0.42, 1.0), vec3f(1.0, 0.30, 0.52), vec3f(1.0, 0.55, 0.22));

@vertex fn light(@builtin(vertex_index) index: u32, light: Light) -> Fragment {
  let corner = index % 6u;
  let way = vec2f(f32(corner == 1u || corner >= 4u), f32(corner == 2u || corner == 3u || corner == 5u));
  let mirrored = index >= 6u;
  let near = light.more.z;
  let tint = u32(light.more.w);
  var inner = INNER;
  var outer = OUTER;
  var ends = light.ends;
  var reach = vec2f(light.more.x);
  var bright = light.more.y;
  if (mirrored) {
    // It stands over the water as far out as it is near, and is seen there as far below as it is above, seen
    // from low over the lake.
    let foot = scene.horizon + (0.03 + 0.17 * near) * scene.unit;
    let below = abs(foot - ends.yw) * 0.34;
    let ripple = sin(scene.time * 1.9 + ends.y * 0.05 + near * 40.0) * 0.004 * scene.unit;
    ends = vec4f(ends.x + ripple, foot + below.x, ends.z + ripple, foot + below.y);
    reach = light.more.x * vec2f(0.62, 1.55);
    bright *= 0.42;
  }
  let low = min(ends.xy, ends.zw) - reach;
  let high = max(ends.xy, ends.zw) + reach;
  let at = mix(low, high, way);
  var out: Fragment;
  out.place = vec4f(at.x / scene.size.x * 2.0 - 1.0, 1.0 - at.y / scene.size.y * 2.0, 0.0, 1.0);
  out.at = at;
  out.ends = ends;
  out.inner = vec4f(inner[tint], light.more.x);
  out.outer = vec4f(outer[tint], bright);
  out.mirrored = f32(mirrored);
  return out;
}

@fragment fn light_colour(in: Fragment) -> @location(0) vec4f {
  let way = in.ends.zw - in.ends.xy;
  let long = length(way);
  let along = clamp(dot(in.at - in.ends.xy, way) / max(long * long, 1e-4), 0.0, 1.0);
  let shape = mix(vec2f(1.0), vec2f(0.62, 1.55), in.mirrored) * in.inner.w;
  let out = length((in.at - in.ends.xy) / shape);
  // A fast one draws a tail behind it, thinner the further back.
  let tail = length((in.at - in.ends.xy - way * along) / shape) / (1.0 - 0.7 * along);
  let near = clamp(1.0 - mix(out, tail, smoothstep(0.1, 0.5, long / in.inner.w) * (1.0 - 0.5 * along)), 0.0, 1.0);
  // A white heart, its colour around it, and a wide, faint light.
  let heart = smoothstep(0.80, 1.0, near) * f32(any(in.inner.rgb > vec3f(0.0)));
  let halo = clamp(1.0 - out, 0.0, 1.0);
  var colour = vec3f(1.0, 0.98, 0.90) * heart + in.inner.rgb * pow(near, 6.5) * 0.95
    + in.outer.rgb * (pow(near, 2.6) * 0.5 + halo * halo * 0.2);
  colour *= in.outer.w;
  if (in.mirrored > 0.5) {
    colour *= 1.0 - land_at(in.place.xy).a;
  }
  let grain = fract(52.9829189 * fract(dot(in.place.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
  return vec4f(max(colour + grain / 255.0, vec3f(0.0)), 0.0);
}
