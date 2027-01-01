// Draws the PNG icons of the iOS app and the web app from assets/icon.svg. Run it in the top folder:
// swift ios/tools/icon.swift
// No asset catalog: compiling one needs a simulator runtime as new as the SDK, which is a large
// extra download.
import AppKit

let icon = NSImage(contentsOfFile: "assets/icon.svg")!
for (path, side) in [
    ("ios/App/Icons/AppIcon60x60@2x.png", 120),
    ("ios/App/Icons/AppIcon60x60@3x.png", 180),
    ("ios/App/Icons/AppIcon76x76@2x~ipad.png", 152),
    ("ios/App/Icons/AppIcon83.5x83.5@2x~ipad.png", 167),
    ("ios/App/Icons/Cover.png", 600), // for the system's player
    ("web/public/icon-192.png", 192),
    ("web/public/icon-512.png", 512),
] {
    let c = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    let all = CGRect(x: 0, y: 0, width: side, height: side)
    // Square and opaque: the system rounds the corners itself
    c.setFillColor(CGColor(srgbRed: 16 / 255, green: 18 / 255, blue: 24 / 255, alpha: 1))
    c.fill(all)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
    icon.draw(in: all)
    let png = NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
    try! png.write(to: URL(fileURLWithPath: path))
}
