import Metal
import QuartzCore
import StaveflowCore
import UIKit

/// Colours of the terminal version (src/keys.rs and src/app.rs).
enum Palette {
    static func rgb(_ r: Int, _ g: Int, _ b: Int, _ a: Float = 1) -> SIMD4<Float> {
        SIMD4(Float(r) / 255, Float(g) / 255, Float(b) / 255, a)
    }
    static let background = rgb(16, 18, 24)
    static let staffBackground = rgb(22, 25, 33)
    static let staff = rgb(92, 98, 114)
    static let ink = rgb(226, 230, 238)
    static let playhead = rgb(212, 84, 96)
    static let hands = [rgb(86, 196, 255), rgb(255, 170, 76)]
    static let bright = [rgb(106, 216, 255), rgb(255, 190, 96)]
    static let done = [rgb(64, 122, 156), rgb(158, 112, 62)]
    static let live = rgb(134, 226, 122)
    /// Behind the next note, and wrong notes (src/reader.rs)
    static let next = rgb(255, 232, 60, 84.0 / 255)
    static let wrong = rgb(255, 72, 72)
    static let laneWhite = rgb(24, 27, 35)
    static let laneBlack = rgb(19, 21, 28)
    static let laneC = rgb(38, 43, 56)
    static let whiteKey = rgb(232, 232, 226)
    static let whiteEdge = rgb(150, 150, 148)
    static let blackKey = rgb(30, 31, 36)

    static func mix(_ a: SIMD4<Float>, _ b: SIMD4<Float>, _ t: Float) -> SIMD4<Float> {
        a + (b - a) * t
    }
}

/// Which keys are on screen and how large, shared by the waterfall and the piano.
struct KeyboardView: Equatable {
    var first: Int // white key number, A0 = 0
    var count: Int

    /// Everything if it fits, otherwise at least the range that is used (as Keyboard::fit does).
    static func fit(width: CGFloat, minKey: CGFloat, low: UInt8, high: UInt8) -> KeyboardView {
        let a = whiteIndex(low), b = whiteIndex(high)
        let need = b - a + 1
        let count = min(52, max(need, Int(width / minKey)))
        return KeyboardView(first: min(max(a - (count - need) / 2, 0), 52 - count), count: count)
    }

    /// For playing by hand: keys of a comfortable size, starting at `base`.
    static func hand(width: CGFloat, base: UInt8) -> KeyboardView {
        let count = min(52, max(8, Int(width / 50)))
        let first = base <= 24 ? 0 : whiteIndex(base)
        return KeyboardView(first: min(first, 52 - count), count: count)
    }

    static func whiteIndex(_ midi: UInt8) -> Int {
        Int((Keys.all[Int(min(max(midi, 21), 108)) - 21].x + 2) / 6)
    }
}

struct Keys {
    var midi: UInt8, x: Float, width: Float, black: Bool

    static let all: [Keys] = (UInt8(21)...108).map { m in
        var k = Keys(midi: m, x: 0, width: 0, black: false)
        _ = sf_key_span(m, &k.x, &k.width, &k.black)
        return k
    }
    static let whites = all.filter { !$0.black }
    static let blacks = all.filter(\.black)
}

/// The three areas, in pixels.
struct StageLayout: Equatable {
    var size = CGSize.zero
    var scale: CGFloat = 2
    var staff = CGRect.zero, fall = CGRect.zero, piano = CGRect.zero

    /// `panel` is the height of controls that lie over the bottom, and `folded` how far they have
    /// moved away, from 0 to 1. The space they leave goes to the staff alone.
    init(points: CGSize, scale: CGFloat, free: Bool, panel: CGFloat = 0, folded: CGFloat = 0) {
        self.scale = scale
        size = CGSize(width: (points.width * scale).rounded(), height: (points.height * scale).rounded())
        let base = max(size.height - (panel * scale).rounded(), 0)
        let extra = ((size.height - base) * folded).rounded()
        let portrait = base > size.width
        // Free play needs keys that are long enough to play on
        let (a, b): (CGFloat, CGFloat) = free ? (0.34, 0.62) : portrait ? (0.36, 0.76) : (0.42, 0.75)
        let y1 = (base * a).rounded() + extra, y2 = (base * b).rounded() + extra
        staff = CGRect(x: 0, y: 0, width: size.width, height: y1)
        fall = CGRect(x: 0, y: y1, width: size.width, height: y2 - y1)
        piano = CGRect(x: 0, y: y2, width: size.width, height: base + extra - y2)
    }
}

/// Everything that changes from frame to frame.
struct StageFrame {
    var layout: StageLayout
    var keyboard: KeyboardView
    var keys = [UInt8](repeating: 0, count: 128)
    var play: SFPlayState?
    var live: SFLiveGeometry?
    /// MIDI note of the lowest computer key; its caps are drawn on the piano when set.
    var typingBase: Int?
}

/// The same for the full screen score.
struct ReadFrame {
    var size: CGSize
    /// Pixels per staff space.
    var space: CGFloat
    var reading: SFReading
    var tick: Double
}

final class Renderer {
    static let playhead: CGFloat = 0.3, livePlayhead: CGFloat = 0.82

    let device: MTLDevice
    let queue: MTLCommandQueue
    private let staffPipe, blockPipe, quadPipe: MTLRenderPipelineState
    private let font = MusicFont()

    // Static, per piece
    private var prims: MTLBuffer?
    private var starts: [Float] = [] // x0 of every primitive
    private var blocks: MTLBuffer?
    private var blockStarts: [Float] = []
    private var bars: [Double] = []
    private var piece: SFGeometry?
    private var headers: [UInt32: ([Prim], Float)] = [:]
    /// The full screen score, and which primitives belong to each line.
    private var sheet: MTLBuffer?
    private var systems: [SFSystem] = []
    /// Asks the engine for the header of a measure.
    var header: (UInt32) -> ([SFPrim], Float) = { _ in ([], 0) }

    // Static, per size
    private var glyphs: Atlas?
    private var glyphEntries: MTLBuffer?
    private var glyphKey = (density: CGFloat(0), brace: CGFloat(0))
    private var labels: Atlas?
    private var labelSize: CGFloat = 0
    private var laneQuads: [Quad] = []
    private var pianoQuads: [Quad] = []
    private var laneKey: (StageLayout, KeyboardView)?
    private var pianoKey: (StageLayout, KeyboardView, [UInt8], Int?)?

    // Per frame
    private let inFlight = DispatchSemaphore(value: 3)
    private var ring: [MTLBuffer]
    private var turn = 0
    private var used = 0
    /// Pixels per staff space in the last frame.
    private(set) var staffSpace: CGFloat = 1
    /// GPU time of the last finished frame.
    private(set) var gpuSeconds = 0.0

    struct Quad {
        var rect: SIMD4<Float>
        var color: SIMD4<Float>
        var uv = SIMD4<Float>()
        var radius: Float = 0
        var pad: (Float, Float, Float) = (0, 0, 0)
    }

    typealias Prim = SFPrim // `pad` carries the atlas index

    private struct StaffUniforms {
        var viewport: SIMD2<Float>
        var origin = SIMD2<Float>()
        var scroll: Float = 0
        var sp: Float
        var tick: Float
        var pad: Float = 0
        var staff = Palette.staff, ink = Palette.ink
        var hand0 = Palette.bright[0], hand1 = Palette.bright[1]
        var done0 = Palette.done[0], done1 = Palette.done[1]
    }

    private struct FallUniforms {
        var viewport: SIMD2<Float>
        var origin: SIMD2<Float>
        var unit: Float
        var height: Float
        var now: Float
        var window: Float
        var rising: UInt32
        var mute0: UInt32
        var mute1: UInt32
        var pad: UInt32 = 0
        var hand0 = Palette.hands[0], hand1 = Palette.hands[1]
        var background = Palette.background
    }

    init?(device: MTLDevice) {
        guard let queue = device.makeCommandQueue(), let lib = device.makeDefaultLibrary()
        else { return nil }
        self.device = device
        self.queue = queue
        func pipe(_ v: String, _ f: String) -> MTLRenderPipelineState? {
            let d = MTLRenderPipelineDescriptor()
            d.vertexFunction = lib.makeFunction(name: v)
            d.fragmentFunction = lib.makeFunction(name: f)
            let c = d.colorAttachments[0]!
            c.pixelFormat = .bgra8Unorm
            c.isBlendingEnabled = true
            c.sourceRGBBlendFactor = .sourceAlpha
            c.destinationRGBBlendFactor = .oneMinusSourceAlpha
            c.sourceAlphaBlendFactor = .zero
            c.destinationAlphaBlendFactor = .one
            return try? device.makeRenderPipelineState(descriptor: d)
        }
        guard let a = pipe("staff_vertex", "staff_fragment"),
              let b = pipe("block_vertex", "box_fragment"),
              let c = pipe("quad_vertex", "box_fragment")
        else { return nil }
        (staffPipe, blockPipe, quadPipe) = (a, b, c)
        let r = (0..<3).compactMap { _ in device.makeBuffer(length: 1 << 18, options: .storageModeShared) }
        guard r.count == 3 else { return nil }
        ring = r
    }

    private static func indexed(_ p: SFPrim) -> SFPrim {
        var p = p
        p.pad = MusicFont.index[p.glyph] ?? 0
        return p
    }

    /// Uploads a piece; the geometry is only read during the call.
    func load(_ g: SFGeometry?) {
        piece = g
        headers = [:]
        prims = nil
        blocks = nil
        guard let g else { return }
        let p = UnsafeBufferPointer(start: g.prims, count: g.prim_count).map(Self.indexed)
        starts = p.map(\.x0)
        prims = device.makeBuffer(bytes: p, length: max(p.count, 1) * MemoryLayout<SFPrim>.stride)
        let b = UnsafeBufferPointer(start: g.blocks, count: g.block_count)
        blockStarts = b.map(\.start)
        if b.count > 0 {
            blocks = device.makeBuffer(bytes: b.baseAddress!, length: b.count * MemoryLayout<SFBlock>.stride)
        }
        bars = Array(UnsafeBufferPointer(start: g.bars, count: g.bar_count))
    }

    /// Uploads the lines of the full screen score, after `load`.
    func load(sheet s: SFSheet) {
        let height = (piece?.bass_y ?? 9) + 4
        let p = UnsafeBufferPointer(start: s.prims, count: s.prim_count).map { p in
            var p = Self.indexed(p)
            // The brace in the atlas has the height that the scrolling staff needs
            if p.glyph == MusicFont.brace { p.a.3 = p.a.1 / height }
            return p
        }
        sheet = device.makeBuffer(bytes: p, length: max(p.count, 1) * MemoryLayout<SFPrim>.stride)
        systems = Array(UnsafeBufferPointer(start: s.systems, count: s.system_count))
    }

    /// First index in `range` for which the sorted array reaches `v`.
    private static func lower(_ a: [Float], _ range: Range<Int>, _ v: Float) -> Int {
        var (lo, hi) = (range.lowerBound, range.upperBound)
        while lo < hi {
            let m = (lo + hi) / 2
            if a[m] < v { lo = m + 1 } else { hi = m }
        }
        return lo
    }

    // MARK: Per-frame buffer

    /// Waits for a free buffer of the ring; `encode` gives it back.
    private func reserve(_ bytes: Int) {
        inFlight.wait()
        turn = (turn + 1) % ring.count
        if ring[turn].length < bytes,
           let b = device.makeBuffer(length: bytes * 2, options: .storageModeShared) {
            ring[turn] = b
        }
        used = 0
    }

    private func bind<T>(_ v: [T], _ e: MTLRenderCommandEncoder) -> Bool {
        let n = v.count * MemoryLayout<T>.stride
        guard n > 0, used + n <= ring[turn].length else { return false }
        v.withUnsafeBytes { ring[turn].contents().advanced(by: used).copyMemory(from: $0.baseAddress!, byteCount: n) }
        e.setVertexBuffer(ring[turn], offset: used, index: 0)
        used += (n + 255) / 256 * 256
        return true
    }

    private func draw(quads: [Quad], viewport: SIMD2<Float>, _ e: MTLRenderCommandEncoder) {
        guard bind(quads, e) else { return }
        var v = viewport
        e.setRenderPipelineState(quadPipe)
        e.setVertexBytes(&v, length: MemoryLayout.size(ofValue: v), index: 1)
        e.setFragmentTexture((labels ?? glyphs)?.texture, index: 0)
        e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: quads.count)
    }

    private static func box(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat,
                            _ c: SIMD4<Float>, radius: CGFloat = 0) -> Quad {
        Quad(rect: SIMD4(Float(x), Float(y), Float(x + w), Float(y + h)), color: c, radius: Float(radius))
    }

    // MARK: Drawing

    /// Encodes one frame. `present` runs before the command buffer is committed.
    @discardableResult
    func render(_ f: StageFrame, to target: MTLTexture,
                present: ((MTLCommandBuffer) -> Void)? = nil) -> MTLCommandBuffer? {
        let live = f.live.map { UnsafeBufferPointer(start: $0.prims, count: $0.prim_count).map(Self.indexed) } ?? []
        let rising = f.live.map { Array(UnsafeBufferPointer(start: $0.blocks, count: $0.block_count)) } ?? []
        prepare(f)
        reserve((laneQuads.count + pianoQuads.count + 200) * MemoryLayout<Quad>.stride
            + (live.count + 100) * MemoryLayout<SFPrim>.stride
            + rising.count * MemoryLayout<SFBlock>.stride + 16 * 256)
        return encode(target, Palette.background, present) { e in
            let l = f.layout
            guard Int(l.size.width) <= target.width, Int(l.size.height) <= target.height,
                  l.staff.height > 8, l.fall.height > 8, l.piano.height > 8 else { return }
            let v = SIMD2(Float(l.size.width), Float(l.size.height))
            e.setViewport(MTLViewport(originX: 0, originY: 0, width: l.size.width,
                                      height: l.size.height, znear: 0, zfar: 1))
            clip(l.fall, e)
            drawFall(f, rising, v, e)
            clip(l.piano, e)
            draw(quads: pianoQuads, viewport: v, e)
            clip(l.staff, e)
            drawStaff(f, live, v, e)
        }
    }

    /// The same for the full screen score.
    @discardableResult
    func render(_ f: ReadFrame, to target: MTLTexture,
                present: ((MTLCommandBuffer) -> Void)? = nil) -> MTLCommandBuffer? {
        prepareGlyphs(space: f.space, brace: CGFloat(piece?.bass_y ?? 9) + 4)
        reserve(4096 + f.reading.slip_count * MemoryLayout<SFPrim>.stride)
        return encode(target, Palette.staffBackground, present) { e in
            guard Int(f.size.width) <= target.width, Int(f.size.height) <= target.height else { return }
            e.setViewport(MTLViewport(originX: 0, originY: 0, width: f.size.width,
                                      height: f.size.height, znear: 0, zfar: 1))
            drawSheet(f, e)
        }
    }

    private func encode(_ target: MTLTexture, _ bg: SIMD4<Float>, _ present: ((MTLCommandBuffer) -> Void)?,
                        _ draw: (MTLRenderCommandEncoder) -> Void) -> MTLCommandBuffer? {
        guard let cmd = queue.makeCommandBuffer() else {
            inFlight.signal()
            return nil
        }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = MTLClearColor(
            red: Double(bg.x), green: Double(bg.y), blue: Double(bg.z), alpha: 1)
        if let e = cmd.makeRenderCommandEncoder(descriptor: pass) {
            draw(e)
            e.endEncoding()
        }
        cmd.addCompletedHandler { [weak self, inFlight] c in
            inFlight.signal()
            let t = c.gpuEndTime - c.gpuStartTime
            DispatchQueue.main.async { self?.gpuSeconds = t }
        }
        present?(cmd)
        cmd.commit()
        return cmd
    }

    private func clip(_ r: CGRect, _ e: MTLRenderCommandEncoder) {
        e.setScissorRect(MTLScissorRect(x: Int(r.minX), y: Int(r.minY), width: Int(r.width), height: Int(r.height)))
    }

    /// Pixels per staff space, and the offset that centres the staves.
    private func staffMetrics(_ f: StageFrame) -> (sp: CGFloat, dy: CGFloat, top: CGFloat, bass: CGFloat) {
        let (top, bottom, bass): (Float, Float, Float)
        if let g = f.live {
            (top, bottom, bass) = (g.top, g.bottom, g.bass_y)
        } else if let g = piece {
            (top, bottom, bass) = (g.top, g.bottom, g.bass_y)
        } else {
            (top, bottom, bass) = (-4, 17, 9)
        }
        let h = CGFloat(bottom - top)
        // A whole number of pixels, so that the staff lines are even; in narrow windows small enough to see some music next to the clefs
        // The extra space keeps the outermost beams off the edges.
        let sp = max(min(f.layout.staff.height / (h + 1), f.layout.staff.width / 30).rounded(.down), 3)
        staffSpace = sp
        let dy = ((f.layout.staff.height - h * sp) / 2).rounded()
        return (sp, dy, CGFloat(top), CGFloat(bass))
    }

    private func prepareGlyphs(space: CGFloat, brace: CGFloat) {
        let want = min(space * 2, 90)
        if glyphs == nil || glyphKey.brace != brace || glyphKey.density < want * 0.7
            || glyphKey.density > want * 1.8 {
            glyphs = Atlas(font.shapes(density: want, braceHeight: brace), device: device, queue: queue,
                           mipmapped: true)
            glyphEntries = glyphs.flatMap {
                device.makeBuffer(bytes: $0.entries, length: $0.entries.count * MemoryLayout<Atlas.Entry>.stride)
            }
            glyphKey = (want, brace)
        }
    }

    /// Rebuilds what depends on the size, the visible keys or the pressed keys.
    private func prepare(_ f: StageFrame) {
        let m = staffMetrics(f)
        prepareGlyphs(space: m.sp, brace: m.bass + 4)

        let l = f.layout, k = f.keyboard
        let unit = l.size.width / CGFloat(k.count * 6)
        let size = min(max(unit * 6 * (f.typingBase == nil && f.live == nil ? 0.5 : 0.3), 7 * l.scale), 15 * l.scale)
            .rounded()
        if labels == nil || labelSize != size {
            labels = Atlas(KeyLabels.shapes(size: size), device: device, queue: queue, mipmapped: false)
            labelSize = size
            pianoKey = nil
        }
        let x = { (u: Float) in ((CGFloat(u) - CGFloat(k.first * 6)) * unit).rounded() }
        if laneKey.map({ $0 != (l, k) }) ?? true {
            laneKey = (l, k)
            laneQuads = []
            for w in Keys.whites {
                let a = x(w.x), b = x(w.x + w.width)
                laneQuads.append(Self.box(a, l.fall.minY, b - a, l.fall.height, Palette.laneWhite))
                if w.midi % 12 == 0 {
                    laneQuads.append(Self.box(a, l.fall.minY, max(1, (unit * 0.8).rounded()), l.fall.height, Palette.laneC))
                }
            }
            for b in Keys.blacks {
                laneQuads.append(Self.box(x(b.x), l.fall.minY, x(b.x + b.width) - x(b.x), l.fall.height, Palette.laneBlack))
            }
        }
        if pianoKey.map({ $0 != (l, k, f.keys, f.typingBase) }) ?? true {
            pianoKey = (l, k, f.keys, f.typingBase)
            buildPiano(f, x: x)
        }
    }

    private func buildPiano(_ f: StageFrame, x: (Float) -> CGFloat) {
        let p = f.layout.piano, s = f.layout.scale
        let blackHeight = (p.height * 0.6).rounded()
        let line = max(1, (s / 2).rounded()), round = 3 * s
        func color(_ m: UInt8) -> SIMD4<Float>? {
            switch f.keys[Int(m)] {
            case 1: return Palette.hands[0]
            case 2: return Palette.hands[1]
            case 3: return Palette.live
            default: return nil
            }
        }
        func cap(_ m: UInt8) -> String? {
            f.typingBase.flatMap { UnicodeScalar(sf_typing_label(Int32(m) - Int32($0))) }
                .flatMap { $0.value == 0 ? nil : String(Character($0)) }
        }
        func label(_ s: String, centre: CGFloat, baseline: CGFloat, _ c: SIMD4<Float>) {
            guard let i = KeyLabels.index[s], let e = labels?.entries[i] else { return }
            let w = CGFloat(e.box.x + e.box.z)
            let at = SIMD2(Float((centre - w / 2).rounded()), Float(baseline.rounded()))
            pianoQuads.append(Quad(rect: SIMD4(at.x, at.y, at.x, at.y) + e.box, color: c, uv: e.uv, radius: -1))
        }
        pianoQuads = []
        for w in Keys.whites {
            let a = x(w.x), b = x(w.x + w.width)
            guard b > 0, a < p.width else { continue }
            // Rounded at the bottom only: the top reaches above the clipped area
            pianoQuads.append(Self.box(a, p.minY - round, b - a, p.height + round, Palette.whiteEdge, radius: round))
            pianoQuads.append(Self.box(a, p.minY - round, b - a - line, p.height + round,
                                       color(w.midi) ?? Palette.whiteKey, radius: round))
            var base = p.maxY - 6 * s
            if w.midi % 12 == 0 {
                label("C\(w.midi / 12 - 1)", centre: (a + b) / 2, baseline: base, Palette.rgb(90, 90, 96))
            }
            base -= labelSize * 1.5
            if let c = cap(w.midi) {
                label(c, centre: (a + b) / 2, baseline: base, Palette.rgb(40, 60, 110))
            }
        }
        for k in Keys.blacks {
            let a = x(k.x), b = x(k.x + k.width)
            guard b > 0, a < p.width else { continue }
            let c = color(k.midi).map { Palette.mix($0, SIMD4<Float>(0, 0, 0, 1), 0.15) } ?? Palette.blackKey
            pianoQuads.append(Self.box(a, p.minY - round, b - a, blackHeight + round, c, radius: round))
            if let t = cap(k.midi) {
                label(t, centre: (a + b) / 2, baseline: p.minY + blackHeight - 6 * s, Palette.rgb(200, 208, 230))
            }
        }
    }

    private func drawFall(_ f: StageFrame, _ rising: [SFBlock], _ v: SIMD2<Float>, _ e: MTLRenderCommandEncoder) {
        let r = f.layout.fall
        var quads = laneQuads
        let window = f.play?.window ?? 4
        if let p = f.play {
            // Every other measure is slightly lighter, to show the metre
            var i = max(0, (bars.firstIndex { $0 >= p.pos } ?? bars.count) - 1)
            while i + 1 < bars.count, bars[i] < p.pos + window {
                if i % 2 == 1 {
                    let y0 = r.maxY - CGFloat(min((bars[i + 1] - p.pos) / window, 1)) * r.height
                    let y1 = r.maxY - CGFloat(max((bars[i] - p.pos) / window, 0)) * r.height
                    quads.append(Self.box(0, y0, r.width, y1 - y0, SIMD4<Float>(1, 1, 1, 9 / 255)))
                }
                i += 1
            }
        }
        draw(quads: quads, viewport: v, e)

        let unit = r.width / CGFloat(f.keyboard.count * 6)
        var u = FallUniforms(
            viewport: v,
            origin: SIMD2(Float(-CGFloat(f.keyboard.first * 6) * unit), Float(r.maxY)),
            unit: Float(unit), height: Float(r.height), now: Float(f.play?.pos ?? 0),
            window: Float(window), rising: f.live == nil ? 0 : 1,
            mute0: f.play?.mute_right == true ? 1 : 0, mute1: f.play?.mute_left == true ? 1 : 0)
        e.setRenderPipelineState(blockPipe)
        e.setVertexBytes(&u, length: MemoryLayout.size(ofValue: u), index: 1)
        if f.live != nil {
            if bind(rising, e) {
                e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: rising.count)
            }
        } else if let g = piece, let blocks {
            e.setVertexBuffer(blocks, offset: 0, index: 0)
            for part in [0..<g.white_count, g.white_count..<g.block_count] {
                let a = Self.lower(blockStarts, part, u.now - g.max_seconds)
                let b = Self.lower(blockStarts, part, u.now + u.window)
                if b > a {
                    e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4,
                                     instanceCount: b - a, baseInstance: a)
                }
            }
        }
    }

    private func fixedHeader(_ p: SFPlayState) -> ([Prim], Float) {
        if let h = headers[p.measure] { return h }
        let (h, w) = header(p.measure)
        headers[p.measure] = (h.map(Self.indexed), w)
        return headers[p.measure]!
    }

    private func drawStaff(_ f: StageFrame, _ live: [Prim], _ v: SIMD2<Float>, _ e: MTLRenderCommandEncoder) {
        let r = f.layout.staff
        let (sp, dy, top, bass) = staffMetrics(f)
        let y0 = r.minY + dy - top * sp // pixel of y = 0
        let line = max(1, (0.11 * sp).rounded())
        func staves(_ x: CGFloat, _ w: CGFloat) -> [Quad] {
            [0, bass].flatMap { s in
                (0..<5).map { Self.box(x, (y0 + (s + CGFloat($0)) * sp - line / 2).rounded(), w, line, Palette.staff) }
            }
        }
        let fixed = f.play.map(fixedHeader)
        let width = CGFloat(fixed?.1 ?? 4.4)
        // Never under the clefs
        let head = max(r.width * (f.live == nil ? Self.playhead : Self.livePlayhead), (width + 2) * sp)
        var quads = [Self.box(0, r.minY, r.width, r.height, Palette.staffBackground)] + staves(0, r.width)
        quads.append(Self.box(head - max(0.06 * sp, 0.5), r.minY, max(0.12 * sp, 1), r.height, Palette.playhead))
        draw(quads: quads, viewport: v, e)

        var u = StaffUniforms(viewport: v, origin: SIMD2(Float(head), Float(y0)), sp: Float(sp), tick: 0)
        func staff(_ first: Int, _ count: Int) {
            guard count > 0, let glyphs else { return }
            e.setRenderPipelineState(staffPipe)
            e.setVertexBytes(&u, length: MemoryLayout.size(ofValue: u), index: 1)
            e.setVertexBuffer(glyphEntries, offset: 0, index: 2)
            e.setFragmentTexture(glyphs.texture, index: 0)
            e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4,
                             instanceCount: count, baseInstance: first)
        }
        var front = fixed?.0 ?? []
        if let p = f.play, let g = piece, let prims {
            (u.scroll, u.tick) = (p.scroll_x, Float(p.tick))
            let left = p.scroll_x + Float((width * sp - head) / sp) - 1
            let right = p.scroll_x + Float((r.width - head) / sp)
            let a = Self.lower(starts, 0..<starts.count, left - g.max_width)
            let b = Self.lower(starts, a..<starts.count, right)
            e.setVertexBuffer(prims, offset: 0, index: 0)
            staff(a, b - a)
        } else if f.live != nil {
            if bind(live, e) { staff(0, live.count) }
            front = [(0xE050, 3), (0xE062, bass + 1)].map { code, y in
                Self.indexed(SFPrim(x0: 0, x1: 0, a: (1.4, Float(y), 1, 0, 0), glyph: code,
                                    start: .infinity, end: .infinity, flags: 0, pad: 0))
            }
        }

        // Clefs, key and time signature stay at the left, over the music that scrolls under them
        quads = [Self.box(0, r.minY, width * sp, r.height, Palette.staffBackground)]
            + staves(sp, width * sp)
        quads.append(Self.box(sp, y0, max(0.16 * sp, 1), (bass + 4) * sp, Palette.ink))
        draw(quads: quads, viewport: v, e)
        front.append(Self.indexed(SFPrim(x0: 0, x1: 0, a: (0.1, Float(bass + 4), 1, 0, 0), glyph: MusicFont.brace,
                                         start: .infinity, end: .infinity, flags: 0, pad: 0)))
        (u.origin.x, u.scroll) = (0, 0)
        if bind(front, e) { staff(0, front.count) }
    }

    private func drawSheet(_ f: ReadFrame, _ e: MTLRenderCommandEncoder) {
        let v = SIMD2(Float(f.size.width), Float(f.size.height)), sp = f.space, r = f.reading
        var quads: [Quad] = []
        if r.ahead {
            quads.append(Self.box(CGFloat(r.ahead_left) * sp, CGFloat(r.ahead_top) * sp,
                                  CGFloat(r.ahead_right - r.ahead_left) * sp,
                                  CGFloat(r.ahead_bottom - r.ahead_top) * sp, Palette.next, radius: 0.4 * sp))
        }
        if r.cursor {
            let x = CGFloat(r.cursor_x) * sp, w = max(0.16 * sp, 1)
            // The eye belongs on the next note
            var color = Palette.playhead
            if r.ahead { color.w = 0.45 }
            quads.append(Self.box(x - w / 2, CGFloat(r.cursor_top) * sp, w,
                                  CGFloat(r.cursor_bottom - r.cursor_top) * sp, color))
        }
        draw(quads: quads, viewport: v, e)
        guard let sheet, let glyphs else { return }
        // Played notes turn back to ink: this is for reading
        var u = StaffUniforms(viewport: v, sp: Float(sp), tick: Float(f.tick), done0: Palette.ink, done1: Palette.ink)
        e.setRenderPipelineState(staffPipe)
        e.setVertexBuffer(sheet, offset: 0, index: 0)
        e.setVertexBuffer(glyphEntries, offset: 0, index: 2)
        e.setFragmentTexture(glyphs.texture, index: 0)
        for p in UnsafeBufferPointer(start: r.places, count: r.place_count) where Int(p.system) < systems.count {
            let s = systems[Int(p.system)]
            u.origin = SIMD2(Float((CGFloat(p.x) * sp).rounded()), Float((CGFloat(p.y) * sp).rounded()))
            e.setVertexBytes(&u, length: MemoryLayout.size(ofValue: u), index: 1)
            e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4,
                             instanceCount: Int(s.count), baseInstance: Int(s.first))
        }
        let slips = UnsafeBufferPointer(start: r.slips, count: r.slip_count).map(Self.indexed)
        if bind(slips, e) {
            u.origin = .zero
            (u.ink, u.staff) = (Palette.wrong, Palette.wrong)
            e.setVertexBytes(&u, length: MemoryLayout.size(ofValue: u), index: 1)
            e.setRenderPipelineState(staffPipe)
            e.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: slips.count)
        }
    }
}
