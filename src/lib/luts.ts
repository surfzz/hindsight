import { api } from "./api";

/** A LUT table: `size` points per side, RGB floats with red changing fastest. */
export interface LutTable {
  size: number;
  data: Float32Array;
}

const tables = new Map<string, Promise<LutTable>>();

/** The table of look `id`, read once and kept. A look that cannot be read is tried again next time. */
export function lutTable(id: string): Promise<LutTable> {
  let p = tables.get(id);
  if (!p) {
    p = api.lutTable(id).then((buf) => {
      const bytes = buf instanceof ArrayBuffer ? buf : new Uint8Array(buf as unknown as number[]).buffer;
      const size = new DataView(bytes).getUint32(0, true);
      const data = new Float32Array(bytes.slice(4));
      if (size < 2 || data.length !== size * size * size * 3) throw new Error("The look cannot be read.");
      return { size, data };
    });
    p.catch(() => tables.delete(id));
    tables.set(id, p);
  }
  return p;
}

/** The table when it is already loaded, so a preview can draw at once. */
const loaded = new Map<string, LutTable>();
export function loadedTable(id: string): LutTable | undefined {
  return loaded.get(id);
}
export function loadTable(id: string): Promise<LutTable> {
  return lutTable(id).then((t) => {
    loaded.set(id, t);
    return t;
  });
}

export function forgetTable(id: string) {
  tables.delete(id);
  loaded.delete(id);
}

/** Looks up one colour (0..1 each) with trilinear blending, like the capture and the export. */
export function sample(t: LutTable, r: number, g: number, b: number, out: number[]) {
  const n = t.size;
  const d = t.data;
  const pos = (v: number) => {
    const x = Math.min(Math.max(v, 0), 1) * (n - 1);
    const lo = Math.min(Math.floor(x), n - 2);
    return [lo, x - lo] as const;
  };
  const [ri, rf] = pos(r);
  const [gi, gf] = pos(g);
  const [bi, bf] = pos(b);
  for (let k = 0; k < 3; k++) {
    const at = (x: number, y: number, z: number) => d[(x + y * n + z * n * n) * 3 + k];
    const c00 = at(ri, gi, bi) * (1 - rf) + at(ri + 1, gi, bi) * rf;
    const c10 = at(ri, gi + 1, bi) * (1 - rf) + at(ri + 1, gi + 1, bi) * rf;
    const c01 = at(ri, gi, bi + 1) * (1 - rf) + at(ri + 1, gi, bi + 1) * rf;
    const c11 = at(ri, gi + 1, bi + 1) * (1 - rf) + at(ri + 1, gi + 1, bi + 1) * rf;
    const c0 = c00 * (1 - gf) + c10 * gf;
    const c1 = c01 * (1 - gf) + c11 * gf;
    out[k] = c0 * (1 - bf) + c1 * bf;
  }
}

/** Applies a look to the pixels of a small picture, in place. */
export function applyToPixels(t: LutTable, strength: number, px: Uint8ClampedArray) {
  const out = [0, 0, 0];
  const s = Math.min(Math.max(strength, 0), 1);
  for (let i = 0; i < px.length; i += 4) {
    const r = px[i] / 255;
    const g = px[i + 1] / 255;
    const b = px[i + 2] / 255;
    sample(t, r, g, b, out);
    // The array rounds to the nearest level by itself.
    px[i] = (r + (out[0] - r) * s) * 255;
    px[i + 1] = (g + (out[1] - g) * s) * 255;
    px[i + 2] = (b + (out[2] - b) * s) * 255;
  }
}

/** The files the import dialog offers. Content decides, so `.lut` and `.txt` are fine too. */
export const LUT_EXTENSIONS = ["cube", "3dl", "dat", "m3d", "csp", "lut", "txt"];

const VERTEX = `#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  uv = vec2(p.x, 1.0 - p.y);
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

const FRAGMENT = `#version 300 es
precision highp float;
precision highp sampler3D;
in vec2 uv;
uniform sampler2D frame;
uniform sampler3D look;
uniform float points;
uniform float strength;
out vec4 color;
void main() {
  vec3 c = texture(frame, uv).rgb;
  vec3 l = texture(look, c * ((points - 1.0) / points) + 0.5 / points).rgb;
  color = vec4(mix(c, l, strength), 1.0);
}`;

/**
 * Draws video frames through a look on the graphics card (WebGL2), the same way the capture
 * does: hardware trilinear blending of the table. Falls back to nothing when WebGL is missing
 * or lost; `ok` says whether it can draw.
 */
export class LookRenderer {
  readonly canvas = document.createElement("canvas");
  private gl: WebGL2RenderingContext | null;
  private program: WebGLProgram | null = null;
  private frame: WebGLTexture | null = null;
  private look: WebGLTexture | null = null;
  private table: LutTable | null = null;
  private strength = 1;
  private lost = false;

  constructor() {
    this.gl = this.canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      preserveDrawingBuffer: true,
      premultipliedAlpha: false,
    });
    this.canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault();
      this.lost = true;
    });
    if (!this.gl) return;
    const gl = this.gl;
    const shader = (type: number, src: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      return s;
    };
    const p = gl.createProgram()!;
    gl.attachShader(p, shader(gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, FRAGMENT));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      console.warn("look preview:", gl.getProgramInfoLog(p));
      this.gl = null;
      return;
    }
    this.program = p;
    this.frame = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, this.frame);
    for (const [k, v] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ]) {
      gl.texParameteri(gl.TEXTURE_2D, k, v);
    }
    this.look = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, this.look);
    for (const [k, v] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE],
    ]) {
      gl.texParameteri(gl.TEXTURE_3D, k, v);
    }
  }

  get ok() {
    return !!this.gl && !this.lost;
  }

  setLook(table: LutTable, strength: number) {
    this.strength = Math.min(Math.max(strength, 0), 1);
    if (!this.ok || table === this.table) return;
    const gl = this.gl!;
    gl.bindTexture(gl.TEXTURE_3D, this.look);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    const n = table.size;
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB16F, n, n, n, 0, gl.RGB, gl.FLOAT, table.data);
    this.table = table;
  }

  /** Draws `source` through the look at `w` by `h` pixels. False when it could not. */
  draw(source: TexImageSource, w: number, h: number): boolean {
    if (!this.ok || !this.table) return false;
    const gl = this.gl!;
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    try {
      gl.viewport(0, 0, w, h);
      gl.useProgram(this.program);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.frame);
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_3D, this.look);
      gl.uniform1i(gl.getUniformLocation(this.program!, "frame"), 0);
      gl.uniform1i(gl.getUniformLocation(this.program!, "look"), 1);
      gl.uniform1f(gl.getUniformLocation(this.program!, "points"), this.table.size);
      gl.uniform1f(gl.getUniformLocation(this.program!, "strength"), this.strength);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      return true;
    } catch {
      return false;
    }
  }

  destroy() {
    this.gl?.getExtension("WEBGL_lose_context")?.loseContext();
    this.gl = null;
    this.canvas.remove();
  }
}
