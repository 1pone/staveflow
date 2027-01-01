/** One-channel texture holding shapes at a fixed scale. */
export interface Shape {
  /** Bounds in texels relative to the origin of the shape, y down. */
  box: [number, number, number, number]
  /** Fills the shape; the origin has been moved to the right place. */
  draw: (c: CanvasRenderingContext2D) => void
}

/** Relative to the origin of the shape: left, top, right, bottom; then the same as uv. */
export type Entry = { box: [number, number, number, number]; uv: [number, number, number, number] }

export class Atlas {
  readonly entries: Entry[]
  readonly texture: WebGLTexture

  /** `unit` turns texels back into the units wanted in `Entry.box`. */
  constructor(private gl: WebGL2RenderingContext, shapes: Shape[], unit: number, mipmapped: boolean) {
    // Tallest first onto shelves; the gap keeps mip levels from bleeding into each other
    const gap = 8
    const boxes = shapes.map(({ box: b }) =>
      [Math.floor(b[0]) - 1, Math.floor(b[1]) - 1, Math.ceil(b[2]) + 1, Math.ceil(b[3]) + 1])
    const w = (i: number) => boxes[i][2] - boxes[i][0]
    const h = (i: number) => boxes[i][3] - boxes[i][1]
    const all = shapes.map((_, i) => i)
    const area = all.reduce((s, i) => s + (w(i) + gap) * (h(i) + gap), 0)
    const width = Math.ceil(Math.max(256, Math.max(...all.map(w)) + 2 * gap, Math.sqrt(area * 1.3)))
    let x = gap, y = gap, shelf = 0
    const at: [number, number][] = []
    for (const i of [...all].sort((a, b) => h(b) - h(a))) {
      if (x + w(i) + gap > width) {
        x = gap
        y += shelf + gap
        shelf = 0
      }
      at[i] = [x, y]
      x += w(i) + gap
      shelf = Math.max(shelf, h(i))
    }
    const height = y + shelf + gap

    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    const c = canvas.getContext('2d', { alpha: false })!
    c.fillStyle = '#000'
    c.fillRect(0, 0, width, height)
    c.fillStyle = '#fff'
    this.entries = shapes.map((s, i) => {
      const [px, py] = at[i], b = boxes[i]
      c.setTransform(1, 0, 0, 1, px - b[0], py - b[1])
      s.draw(c)
      return {
        box: b.map((v) => v * unit) as Entry['box'],
        uv: [px / width, py / height, (px + w(i)) / width, (py + h(i)) / height],
      }
    })

    this.texture = gl.createTexture()!
    gl.bindTexture(gl.TEXTURE_2D, this.texture)
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, canvas)
    if (mipmapped) gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, mipmapped ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    // Safari keeps the memory of forgotten canvases for a while
    canvas.width = canvas.height = 0
  }

  delete() { this.gl.deleteTexture(this.texture) }
}

/** Outlines from Bravura, and from Edwin for words such as cresc., in staff spaces. */
export class MusicFont {
  static readonly BRACE = 0xe000
  /** Code point to index in the atlas. */
  readonly index = new Map<number, number>()
  private outlines: { code: number; path: Path2D; box: [number, number, number, number] }[] = []

  constructor(data: DataView) {
    for (let i = 0; i < data.byteLength;) {
      const code = data.getUint32(i, true), n = data.getUint32(i + 4, true)
      i += 8
      const path = new Path2D()
      const box: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity]
      for (let k = 0; k < n; k++, i += 28) {
        const kind = data.getUint32(i, true)
        const v = Array.from({ length: [2, 2, 4, 6, 0][kind] }, (_, j) => data.getFloat32(i + 4 + j * 4, true))
        for (let j = 0; j < v.length; j += 2) {
          box[0] = Math.min(box[0], v[j])
          box[1] = Math.min(box[1], v[j + 1])
          box[2] = Math.max(box[2], v[j])
          box[3] = Math.max(box[3], v[j + 1])
        }
        if (kind === 0) path.moveTo(v[0], v[1])
        else if (kind === 1) path.lineTo(v[0], v[1])
        else if (kind === 2) path.quadraticCurveTo(v[0], v[1], v[2], v[3])
        else if (kind === 3) path.bezierCurveTo(v[0], v[1], v[2], v[3], v[4], v[5])
        else path.closePath()
      }
      this.index.set(code, this.outlines.length)
      this.outlines.push({ code, path, box: n ? box : [0, 0, 0, 0] })
    }
  }

  /** `density` is texels per staff space; the brace is stretched to `brace` spaces. */
  shapes(density: number, brace: number): Shape[] {
    return this.outlines.map(({ code, path, box: b }) => {
      const [sx, sy] = code === MusicFont.BRACE ? [2 * density, (brace / 4) * density] : [density, density]
      return {
        box: [b[0] * sx, b[1] * sy, b[2] * sx, b[3] * sy],
        draw: (c) => {
          c.scale(sx, sy)
          c.fill(path)
        },
      }
    })
  }
}

/** Text on the keys. */
export function labelShapes(texts: string[], size: number): Shape[] {
  const font = `500 ${size}px ui-monospace, "SF Mono", Menlo, "DejaVu Sans Mono", Consolas, monospace`
  const c = document.createElement('canvas').getContext('2d')!
  c.font = font
  return texts.map((t) => {
    const m = c.measureText(t)
    return {
      box: [-m.actualBoundingBoxLeft, -m.actualBoundingBoxAscent, m.actualBoundingBoxRight, m.actualBoundingBoxDescent],
      draw: (d) => {
        d.font = font
        d.fillText(t, 0, 0)
      },
    }
  })
}
