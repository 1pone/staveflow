// Draws the app icon at 1024 pixels: swift ios/tools/icon.swift <Bravura.otf> <output.png>
// App/Icons holds it scaled with `sips -z`. No asset catalog: compiling one needs a simulator
// runtime as new as the SDK, which is a large extra download.
import AppKit

let side = 1024.0
let rgb = { (r: Double, g: Double, b: Double) in CGColor(srgbRed: r / 255, green: g / 255, blue: b / 255, alpha: 1) }
let c = CGContext(data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0,
                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
c.setFillColor(rgb(16, 18, 24))
c.fill(CGRect(x: 0, y: 0, width: side, height: side))
// Staff
let gap = 104.0, low = 304.0
c.setFillColor(rgb(92, 98, 114))
for i in 0..<5 { c.fill(CGRect(x: 0, y: low + Double(i) * gap - 6, width: side, height: 12)) }
// Falling notes
for (x, y, h, color) in [(588.0, 520.0, 260.0, rgb(86, 196, 255)), (764.0, 200.0, 300.0, rgb(255, 170, 76))] {
    c.setFillColor(color)
    c.addPath(CGPath(roundedRect: CGRect(x: x, y: y, width: 132, height: h), cornerWidth: 30, cornerHeight: 30, transform: nil))
    c.fillPath()
}
let font = CTFontCreateWithGraphicsFont(CGFont(CGDataProvider(url: URL(fileURLWithPath: CommandLine.arguments[1]) as CFURL)!)!,
                                        gap * 4, nil, nil)
var ch: [UniChar] = [0xE050], glyph: [CGGlyph] = [0]
CTFontGetGlyphsForCharacters(font, &ch, &glyph, 1)
var t = CGAffineTransform(translationX: 180, y: low + gap)
c.setFillColor(rgb(226, 230, 238))
c.addPath(CTFontCreatePathForGlyph(font, glyph[0], &t)!)
c.fillPath()
let png = NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
try! png.write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
