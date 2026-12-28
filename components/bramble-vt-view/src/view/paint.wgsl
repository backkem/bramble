// A terminal, in one draw: for each pixel its cell is looked up, and what stands in it.

// As `Board::set` writes it.
struct Setting {
  left_top: vec2i,
  cell: vec2u,
  size: vec2u,
  // The first row seen, of all, and how many of them go round.
  first: u32,
  ring: u32,
  cursor: vec2u,
  // 0 none, 1 a block, 2 a bar, 3 a line beneath, 4 an outline; and over how many cells.
  shape: u32,
  wide: u32,
  line: u32,
  baseline: u32,
  tiles: u32,
  reversed: u32,
  chosen: vec2u,
  ground: u32,
  ink: u32,
  chosen_ground: u32,
  above: u32,
}

@group(0) @binding(0) var<uniform> s: Setting;
@group(0) @binding(1) var<storage, read> cells: array<u32>;
@group(0) @binding(2) var<storage, read> looks: array<vec4u>;
@group(0) @binding(3) var<storage, read> slots: array<u32>;
@group(0) @binding(4) var pictures: texture_2d<f32>;

@vertex
fn whole(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {
  // One triangle, larger than the picture.
  return vec4f(f32(n & 1u) * 4.0 - 1.0, f32(n >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn colour(packed: u32) -> vec3f {
  return unpack4x8unorm(packed).rgb;
}

@fragment
fn paint(@builtin(position) position: vec4f) -> @location(0) vec4f {
  let at = vec2i(position.xy);
  // To the left of the first cell and above it these are large numbers.
  let inside = vec2u(at - s.left_top);
  let place = inside / s.cell;
  if (any(place >= s.size) || u32(at.y) < s.above) {
    return vec4f(colour(select(s.ground, s.ink, s.reversed != 0u)), 1.0);
  }
  let within = inside - place * s.cell;

  var row = s.first + place.y;
  if (s.first < s.ring && row >= s.ring) {
    row -= s.ring;
  }
  let cell = cells[row * s.size.x + place.x];
  let look = looks[cell >> 16u];
  // Its lines, and its face, which is the style's too.
  let lines = look.w;
  let slot = (cell & 0xffffu) * 4u + ((lines >> 8u) & 3u);
  let tile = (slots[slot >> 1u] >> ((slot & 1u) * 16u)) & 0xffffu;

  var cover = 0.0;
  if (tile != 0u) {
    let corner = vec2u(tile % s.tiles, tile / s.tiles) * s.cell;
    cover = textureLoad(pictures, corner + within, 0).r;
  }
  var ink = colour(look.x);
  var ground = colour(look.y);
  if (s.reversed != 0u) {
    let turned = ink;
    ink = ground;
    ground = turned;
  }
  let number = place.y * s.size.x + place.x;
  if (number >= s.chosen.x && number < s.chosen.y) {
    ground = colour(s.chosen_ground);
  }

  // The cursor's cells: over them its colour lies behind the letter, or a part of them is of it.
  let there = place - s.cursor;
  let is_there = s.shape != 0u && place.y == s.cursor.y && there.x < s.wide;
  if (is_there && s.shape == 1u) {
    ground = colour(s.ink);
    ink = colour(s.ground);
  }
  var pixel = mix(ground, ink, cover);

  if ((lines & 0xffu) != 0u) {
    let beneath = lines & 7u;
    // As far beneath the letters as there is room for two lines and what is between them.
    let top = min(s.baseline + s.line, s.cell.y - s.line * 3u);
    let down = within.y - top;
    var is_line = false;
    switch beneath {
      case 1u: { is_line = down < s.line; }
      case 2u: { is_line = down < s.line || down - 2u * s.line < s.line; }
      case 3u: {
        // A wave, one in each cell.
        let turn = f32(within.x) / f32(s.cell.x) * 6.2831853;
        let off = f32(down) - f32(s.line) * (1.0 + sin(turn));
        is_line = down < 3u * s.line && off >= -0.5 && off < f32(s.line) - 0.5;
      }
      case 4u: { is_line = down < s.line && within.x / s.line % 2u == 0u; }
      case 5u: { is_line = down < s.line && within.x * 3u / s.cell.x != 1u; }
      default: {}
    }
    if (is_line) {
      pixel = colour(look.z);
    }
    let middle = s.baseline - s.cell.y / 4u;
    if (((lines & 8u) != 0u && within.y - middle < s.line) || ((lines & 16u) != 0u && within.y < s.line)) {
      pixel = ink;
    }
  }

  if (is_there && s.shape > 1u) {
    let x = there.x * s.cell.x + within.x;
    let thick = max(s.line, 1u);
    let is_side = x < thick || x >= s.wide * s.cell.x - thick;
    let is_end = within.y < thick || within.y >= s.cell.y - thick;
    if ((s.shape == 2u && x < thick + thick / 2u) || (s.shape == 3u && within.y >= s.cell.y - thick) || (s.shape == 4u && (is_side || is_end))) {
      pixel = colour(s.ink);
    }
  }
  return vec4f(pixel, 1.0);
}
