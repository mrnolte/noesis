// The colors of the UI as the tests compute with them: the palettes of the token file, colors laid over each other, the
// contrast WCAG defines, and how far apart two colors look, also to the color-blind.

/** The rules of `css` in their order: the selectors and the declarations by property. */
function rules(css) {
  const plain = css.replace(/\/\*[\s\S]*?\*\//g, "").replace(/@import[^;]*;/g, "");
  return [...plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    selectors: m[1].split(",").map((s) => s.trim()),
    declarations: [...m[2].matchAll(/([\w-]+)\s*:\s*([^;]+);/g)].map((d) => [d[1], d[2].trim()]),
  }));
}

/** The declarations of the rule `selector` in `css`, by property; the last rule of that selector. */
export function rule(css, selector) {
  return new Map(rules(css).findLast((r) => r.selectors.includes(selector))?.declarations);
}

/** What `css` says of an element with the classes `classes` in the states `states` (`disabled`) alone, by property: the
 *  more precise rule counts, then the later one. */
export function styleOf(css, classes, states = []) {
  const found = [];
  for (const { selectors, declarations } of rules(css)) {
    for (const selector of selectors) {
      const parts = selector.match(/:not\([^)]*\)|[.:][\w-]+/g) ?? [];
      if (parts.join("") !== selector) continue;
      const holds = (part) => (part.startsWith(":not(") ? !holds(part.slice(5, -1)) : (part.startsWith(".") ? classes : states).includes(part.slice(1)));
      if (parts.every(holds)) found.push([parts.length, declarations]);
    }
  }
  return new Map(found.sort(([a], [b]) => a - b).flatMap(([, declarations]) => declarations));
}

/** The selectors of the themes in the token file. The light theme is there twice: by the choice of the user and by the
 *  system. */
const THEMES = { dark: ':root[data-theme="dark"]', light: ':root[data-theme="light"]', "light by the system": ':root:not([data-theme="dark"])' };

/** The custom properties of each theme in `css`: its own laid over those of `:root`, which hold the dark theme and what
 *  the themes share. */
export function palettes(css) {
  const base = rules(css).flatMap((r) => (r.selectors.includes(":root") ? r.declarations : []));
  return Object.fromEntries(
    Object.entries(THEMES).map(([theme, selector]) => {
      const own = rule(css, selector);
      if (own.size === 0) throw new Error(`no palette ${selector}`);
      return [theme, new Map([...base, ...own])];
    }),
  );
}

/** `value` as red, green, blue (0 to 255) and opacity (0 to 1): a hex color, `rgb()`, `rgba()`, or a `color-mix` with
 *  `transparent`; `var()` reads `tokens`. */
export function parse(value, tokens = new Map()) {
  const text = value?.trim() ?? "";
  const name = text.match(/^var\((--[\w-]+)\)$/)?.[1];
  if (name) return parse(tokens.get(name), tokens);
  const hex = text.match(/^#([0-9a-f]{3,8})$/i)?.[1];
  if (hex && [3, 4, 6, 8].includes(hex.length)) {
    const pairs = hex.length < 6 ? [...hex].map((c) => c + c) : hex.match(/../g);
    const [r, g, b, a = 255] = pairs.map((p) => Number.parseInt(p, 16));
    return [r, g, b, a / 255];
  }
  const rgb = text.match(/^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/);
  if (rgb) return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3]), Number(rgb[4] ?? 1)];
  const mix = text.match(/^color-mix\(in srgb,\s*(.+?)\s+([\d.]+)%,\s*transparent\)$/);
  if (mix) {
    const [r, g, b, a] = parse(mix[1], tokens);
    return [r, g, b, a * (Number(mix[2]) / 100)];
  }
  throw new Error(`not a color: ${value}`);
}

/** The color seen where `layers` lie over each other, the lowest first; the lowest must be opaque. Each is what `parse`
 *  reads. */
export function seen(layers, tokens = new Map()) {
  const [ground, ...above] = layers.map((layer) => parse(layer, tokens));
  if (ground[3] !== 1) throw new Error(`nothing is known below ${layers[0]}`);
  return above.reduce((below, top) => [0, 1, 2].map((i) => top[i] * top[3] + below[i] * (1 - top[3])).concat(1), ground);
}

/** The contrast of two colors as WCAG defines it, 1 to 21; each a value `parse` reads or what `seen` gave. A translucent
 *  first color counts as it looks on the second. */
export function contrast(a, b, tokens = new Map()) {
  const ground = Array.isArray(b) ? b : seen([b], tokens);
  const [r, g, bl, alpha] = Array.isArray(a) ? a : parse(a, tokens);
  const top = [r, g, bl].map((c, i) => c * alpha + ground[i] * (1 - alpha));
  const luminance = (rgb) => {
    const [red, green, blue] = rgb.slice(0, 3).map(linear);
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  };
  const [dark, light] = [luminance(top), luminance(ground)].sort((x, y) => x - y);
  return (light + 0.05) / (dark + 0.05);
}

const linear = (c) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4);

/** How people see colors: all of them, or without the cones for green or for red (Machado, Oliveira and Fernandes 2009,
 *  at full strength; on linear light). */
export const SIGHTS = {
  full: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
  "without green": [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.01182, 0.04294, 0.968881]],
  "without red": [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
};

/** An opaque color (red, green, blue, 0 to 255) as `sight` of `SIGHTS` sees it. */
export function asSeen(color, sight) {
  const light = color.slice(0, 3).map(linear);
  return SIGHTS[sight].map((row) => {
    const c = Math.min(1, Math.max(0, row.reduce((sum, part, i) => sum + part * light[i], 0)));
    return 255 * (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
  });
}

/** An opaque color in CIELAB, under D65. */
function lab(color) {
  const [r, g, b] = color.slice(0, 3).map(linear);
  const f = (t) => (t > 216 / 24389 ? Math.cbrt(t) : (t * 24389) / 27 / 116 + 16 / 116);
  const x = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
  const y = f(0.2126729 * r + 0.7151522 * g + 0.072175 * b);
  const z = f((0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883);
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}

/** How far apart two opaque colors look (CIEDE2000): about 1 is the least that can be seen side by side. */
export function difference(one, other) {
  return labDifference(lab(one), lab(other));
}

/** CIEDE2000 of two colors in CIELAB. */
export function labDifference([l1, a1, b1], [l2, a2, b2]) {
  const rad = Math.PI / 180;
  const seventh = (c) => Math.sqrt(c ** 7 / (c ** 7 + 25 ** 7));
  const stretch = 1 + 0.5 * (1 - seventh((Math.hypot(a1, b1) + Math.hypot(a2, b2)) / 2));
  const [c1, c2] = [Math.hypot(a1 * stretch, b1), Math.hypot(a2 * stretch, b2)];
  const hue = (a, b) => (a === 0 && b === 0 ? 0 : (Math.atan2(b, a) / rad + 360) % 360);
  const [h1, h2] = [hue(a1 * stretch, b1), hue(a2 * stretch, b2)];
  const grey = c1 * c2 === 0;
  let turn = grey ? 0 : h2 - h1;
  if (turn > 180) turn -= 360;
  else if (turn < -180) turn += 360;
  const l = (l1 + l2) / 2;
  const c = (c1 + c2) / 2;
  let h = grey ? h1 + h2 : (h1 + h2) / 2;
  if (!grey && Math.abs(h1 - h2) > 180) h += h1 + h2 < 360 ? 180 : -180;
  const t = 1 - 0.17 * Math.cos((h - 30) * rad) + 0.24 * Math.cos(2 * h * rad) + 0.32 * Math.cos((3 * h + 6) * rad) - 0.2 * Math.cos((4 * h - 63) * rad);
  const dl = (l2 - l1) / (1 + (0.015 * (l - 50) ** 2) / Math.sqrt(20 + (l - 50) ** 2));
  const dc = (c2 - c1) / (1 + 0.045 * c);
  const dh = (2 * Math.sqrt(c1 * c2) * Math.sin((turn / 2) * rad)) / (1 + 0.015 * c * t);
  const rotation = -2 * seventh(c) * Math.sin(60 * Math.exp(-(((h - 275) / 25) ** 2)) * rad);
  return Math.sqrt(dl ** 2 + dc ** 2 + dh ** 2 + rotation * dc * dh);
}
