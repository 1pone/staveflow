import CoreText
import Metal
import StaveflowCore
import UIKit

/// One-channel texture holding shapes at a fixed scale.
final class Atlas {
    struct Entry {
        var box = SIMD4<Float>() // relative to the origin of the shape, y down
        var uv = SIMD4<Float>()
    }

    /// A shape in its own units (y up, as in fonts), and how many texels one unit takes.
    struct Shape {
        var path: CGPath
        var scale: CGFloat
        /// Turns the texel box back into the units wanted in `Entry.box`.
        var unit: CGFloat
    }

    private(set) var entries: [Entry]
    let texture: MTLTexture

    init?(_ shapes: [Shape], device: MTLDevice, queue: MTLCommandQueue, mipmapped: Bool) {
        entries = Array(repeating: Entry(), count: shapes.count)
        // Tallest first onto shelves; the gap keeps mip levels from bleeding into each other
        let gap: CGFloat = 8
        var spots: [(Int, CGRect, CGPoint)] = []
        let boxes = shapes.map { s in
            s.path.boundingBoxOfPath.applying(.init(scaleX: s.scale, y: s.scale))
                .insetBy(dx: -1, dy: -1).integral
        }
        let area = boxes.reduce(0) { $0 + ($1.width + gap) * ($1.height + gap) }
        let widest = boxes.map(\.width).max() ?? 1
        let width = max(256, widest + 2 * gap, (area * 1.3).squareRoot()).rounded(.up)
        var at = CGPoint(x: gap, y: gap), shelf: CGFloat = 0
        for i in shapes.indices.sorted(by: { boxes[$0].height > boxes[$1].height })
        where !shapes[i].path.isEmpty {
            let b = boxes[i]
            if at.x + b.width + gap > width {
                at = CGPoint(x: gap, y: at.y + shelf + gap)
                shelf = 0
            }
            spots.append((i, b, at))
            at.x += b.width + gap
            shelf = max(shelf, b.height)
        }
        let (w, h) = (Int(width), Int(at.y + shelf + gap))
        guard w <= 8192, h <= 8192,
              let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8,
                                  bytesPerRow: w, space: CGColorSpaceCreateDeviceGray(),
                                  bitmapInfo: CGImageAlphaInfo.none.rawValue),
              let data = ctx.data
        else { return nil }
        ctx.setFillColor(gray: 1, alpha: 1)
        for (i, b, p) in spots {
            let s = shapes[i]
            ctx.saveGState()
            // The bitmap is stored top row first, while the context has y up
            ctx.translateBy(x: p.x - b.minX, y: CGFloat(h) - p.y - b.height - b.minY)
            ctx.scaleBy(x: s.scale, y: s.scale)
            ctx.addPath(s.path)
            ctx.fillPath()
            ctx.restoreGState()
            let k = s.unit / s.scale
            entries[i] = Entry(
                box: SIMD4(Float(b.minX * k), Float(-b.maxY * k),
                           Float(b.maxX * k), Float(-b.minY * k)),
                uv: SIMD4(Float(p.x) / Float(w), Float(p.y) / Float(h),
                          Float(p.x + b.width) / Float(w), Float(p.y + b.height) / Float(h)))
        }
        let d = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .r8Unorm, width: w, height: h, mipmapped: mipmapped)
        d.usage = .shaderRead
        guard let t = device.makeTexture(descriptor: d) else { return nil }
        t.replace(region: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0, withBytes: data,
                  bytesPerRow: ctx.bytesPerRow)
        if t.mipmapLevelCount > 1, let c = queue.makeCommandBuffer(),
           let b = c.makeBlitCommandEncoder() {
            b.generateMipmaps(for: t)
            b.endEncoding()
            c.commit()
        }
        texture = t
    }
}

/// Outlines from Bravura, and from Edwin for words such as cresc., in staff spaces.
final class MusicFont {
    static let brace: UInt32 = 0xE000
    /// The wavy line of an arpeggio. It lies flat in the font and stands upright in scores.
    static let arpeggio: UInt32 = 0xEAA9
    /// Bold letters are this far above their characters.
    static let bold: UInt32 = 0xF000
    /// The glyphs the engine uses; the index into this list is the index into the atlas.
    static let codes: [UInt32] = [
        0xE000...0xE000, 0xE050...0xE062, 0xE080...0xE089, 0xE0A2...0xE0A4, 0xE1E7...0xE1E7,
        0xE240...0xE249, 0xE260...0xE264, 0xE4A0...0xE4A5, 0xE4A8...0xE4A9, 0xE4AC...0xE4AD,
        0xE4C0...0xE4C1, 0xE4E3...0xE4EA, 0xE510...0xE510, 0xE520...0xE53D, 0xE566...0xE568, 0xE56C...0xE56D,
        0xE650...0xE650, 0xE655...0xE655,
        0xE880...0xE889, 0xEAA4...0xEAA4, arpeggio...arpeggio, 0xED10...0xED15,
        0x21...0x7E, 0xC0...0xFF, bold + 0x21...bold + 0x7E, bold + 0xC0...bold + 0xFF,
    ].flatMap { (r: ClosedRange<UInt32>) in Array(r) }
    static let index = Dictionary(uniqueKeysWithValues: codes.enumerated().map { ($1, UInt32($0)) })

    private let paths: [CGPath]

    init() {
        func font(_ get: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> CTFont {
            var n = 0
            let bytes = get(&n)!
            let data = CFDataCreateWithBytesNoCopy(nil, bytes, n, kCFAllocatorNull)!
            // One em is four staff spaces
            return CTFontCreateWithGraphicsFont(CGFont(CGDataProvider(data: data)!)!, 4, nil, nil)
        }
        let music = font { sf_font_data($0) }, text = font { sf_text_font_data($0) }
        let heading = font { sf_bold_font_data($0) }
        paths = Self.codes.map { code in
            let font = code < 0x100 ? text : code >= Self.bold ? heading : music
            var ch = [UniChar(code >= Self.bold ? code - Self.bold : code)], g = [CGGlyph(0)]
            guard CTFontGetGlyphsForCharacters(font, &ch, &g, 1) else { return CGMutablePath() }
            var t = code == Self.arpeggio
                ? CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: 0.48, ty: 0) : .identity
            return CTFontCreatePathForGlyph(font, g[0], &t) ?? CGMutablePath()
        }
    }

    /// `density` is texels per staff space; the brace is stretched to `braceHeight` spaces.
    func shapes(density: CGFloat, braceHeight: CGFloat) -> [Atlas.Shape] {
        zip(Self.codes, paths).map { code, path in
            var p = path
            if code == Self.brace {
                var t = CGAffineTransform(scaleX: 2, y: braceHeight / 4)
                p = path.copy(using: &t) ?? path
            }
            return Atlas.Shape(path: p, scale: density, unit: 1)
        }
    }
}

/// Text on the keys: C1...C8 and the caps of the computer keyboard.
enum KeyLabels {
    static let all: [String] = (1...8).map { "C\($0)" }
        + (0..<32).compactMap { UnicodeScalar(sf_typing_label($0)).map { String(Character($0)) } }
    static let index = Dictionary(uniqueKeysWithValues: all.enumerated().map { ($1, $0) })

    static func shapes(size: CGFloat) -> [Atlas.Shape] {
        let font = UIFont.monospacedSystemFont(ofSize: size, weight: .medium) as CTFont
        return all.map { s in
            let path = CGMutablePath()
            var x: CGFloat = 0
            for ch in s.utf16 {
                var c = [ch], g = [CGGlyph(0)]
                CTFontGetGlyphsForCharacters(font, &c, &g, 1)
                if let p = CTFontCreatePathForGlyph(font, g[0], nil) {
                    path.addPath(p, transform: .init(translationX: x, y: 0))
                }
                x += CTFontGetAdvancesForGlyphs(font, .horizontal, &g, nil, 1)
            }
            return Atlas.Shape(path: path, scale: 1, unit: 1)
        }
    }
}
