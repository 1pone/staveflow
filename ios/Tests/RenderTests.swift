import Metal
import StaveflowCore
import XCTest
@testable import Staveflow

final class RenderTests: XCTestCase {
    private var app: OpaquePointer!, audio: OpaquePointer!, midi: OpaquePointer!
    private var home: URL!

    override func setUpWithError() throws {
        home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        app = sf_app_new(home.path, 48000, &audio, &midi, nil)
        XCTAssertNotNil(app)
    }

    override func tearDown() {
        sf_app_free(app)
        sf_render_free(audio)
        sf_midi_free(midi)
        try? FileManager.default.removeItem(at: home)
    }

    private struct Picture {
        var width: Int, height: Int, bytes: [UInt8] // BGRA

        func count(_ area: CGRect, _ match: (Int, Int, Int) -> Bool) -> Int {
            var n = 0
            for y in Int(area.minY)..<Int(area.maxY) {
                for x in Int(area.minX)..<Int(area.maxX) {
                    let i = (y * width + x) * 4
                    if match(Int(bytes[i + 2]), Int(bytes[i + 1]), Int(bytes[i])) { n += 1 }
                }
            }
            return n
        }

        /// Kept when RENDER_OUT names a folder, for comparison with the terminal version.
        func save(_ name: String) throws {
            guard let dir = ProcessInfo.processInfo.environment["RENDER_OUT"] else { return }
            var copy = bytes
            let c = CGContext(data: &copy, width: width, height: height, bitsPerComponent: 8,
                              bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                              bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)!
            try UIImage(cgImage: c.makeImage()!).pngData()!.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name + ".png"))
        }
    }

    private func draw(_ r: Renderer, _ f: StageFrame) throws -> Picture {
        try draw(r, f.layout.size) { r.render(f, to: $0) }
    }

    private func draw(_ r: Renderer, _ size: CGSize, _ render: (MTLTexture) -> MTLCommandBuffer?) throws -> Picture {
        let (w, h) = (Int(size.width), Int(size.height))
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: w, height: h, mipmapped: false)
        d.usage = [.renderTarget, .shaderRead]
        let t = try XCTUnwrap(r.device.makeTexture(descriptor: d))
        let c = try XCTUnwrap(render(t))
        c.waitUntilCompleted()
        XCTAssertNil(c.error)
        var b = [UInt8](repeating: 0, count: w * h * 4)
        t.getBytes(&b, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
        return Picture(width: w, height: h, bytes: b)
    }

    private func renderer() throws -> Renderer {
        let r = try XCTUnwrap(Renderer(device: XCTUnwrap(MTLCreateSystemDefaultDevice())))
        r.header = { [app] m in
            var n = 0, w: Float = 0
            let p = sf_header(app, m, &n, &w)
            return (Array(UnsafeBufferPointer(start: p, count: n)), w)
        }
        return r
    }

    /// Produces sound until `seconds` have passed; returns the peak.
    private func sound(_ seconds: Double, from host: Double) -> Float {
        var peak: Float = 0
        var l = [Float](repeating: 0, count: 480), r = l
        for i in 0..<Int(seconds * 100) {
            sf_render(audio, host + Double(i) / 100, &l, &r, 480)
            peak = max(peak, l.map(abs).max()!, r.map(abs).max()!)
        }
        return peak
    }

    func testFoldedControlsGiveTheirSpaceToTheStaff() {
        for size in [CGSize(width: 667, height: 331), CGSize(width: 390, height: 700), CGSize(width: 1194, height: 780)] {
            let plain = StageLayout(points: CGSize(width: size.width, height: size.height - 88), scale: 2, free: false)
            let open = StageLayout(points: size, scale: 2, free: false, panel: 88)
            let half = StageLayout(points: size, scale: 2, free: false, panel: 88, folded: 0.5)
            let folded = StageLayout(points: size, scale: 2, free: false, panel: 88, folded: 1)
            // Unfolded, everything is where it is without a panel
            XCTAssertEqual([open.staff, open.fall, open.piano], [plain.staff, plain.fall, plain.piano])
            for (l, extra) in [(half, 88.0), (folded, 176.0)] {
                XCTAssertEqual(l.staff.height, open.staff.height + extra)
                XCTAssertEqual(l.fall.height, open.fall.height)
                XCTAssertEqual(l.piano.height, open.piano.height)
                XCTAssertEqual(l.piano.maxY, open.piano.maxY + extra)
            }
            XCTAssertEqual(folded.piano.maxY, folded.size.height)
        }
    }

    func testEveryBuiltInPieceOpensRendersAndSounds() throws {
        let r = try renderer()
        // With this height the staff is 380 pixels high, like the snapshot example
        let layout = StageLayout(points: CGSize(width: 1800, height: 905), scale: 1, free: false)
        XCTAssertEqual(layout.staff.height, 380)
        let times: [Double] = [5, 5, 5, 20, 231]
        XCTAssertEqual(sf_library_count(app), times.count)
        for (i, t) in times.enumerated() {
            XCTAssertTrue(sf_open(app, i))
            var g = SFGeometry()
            XCTAssertTrue(sf_geometry(app, &g))
            r.load(g)
            sf_seek(app, t)
            var s = SFPlayState()
            XCTAssertTrue(sf_play_state(app, &s))
            var f = StageFrame(layout: layout, keyboard: .fit(width: 1800, minKey: 11, low: g.low_key, high: g.high_key))
            f.play = s
            sf_keys(app, &f.keys)
            let p = try draw(r, f)
            try p.save("piece\(i)-\(Int(t))")
            // Unplayed notes, played notes, falling notes and white keys are all there
            XCTAssertGreaterThan(p.count(layout.staff) { r, g, b in r > 200 && g > 200 && b > 200 }, 3000, "piece \(i)")
            XCTAssertGreaterThan(p.count(layout.staff) { r, _, b in b > r + 60 || r > b + 60 }, 300, "piece \(i)")
            XCTAssertGreaterThan(p.count(layout.fall) { r, _, b in b > r + 80 || r > b + 80 }, 2000, "piece \(i)")
            XCTAssertGreaterThan(p.count(layout.piano) { r, g, b in r > 200 && g > 200 && b > 200 }, 100_000)
            sf_play(app, true)
            XCTAssertGreaterThan(sound(2, from: 100 + 10 * Double(i)), 0.02, "piece \(i) is silent")
        }
    }

    func testFullScreenScore() throws {
        let r = try renderer()
        XCTAssertTrue(sf_open(app, 4))
        var g = SFGeometry()
        XCTAssertTrue(sf_geometry(app, &g))
        r.load(g)
        let size = CGSize(width: 1000, height: 1400)
        for paged in [true, false] {
            let space = sf_read_layout(app, 1000, 1400, 9, paged)
            XCTAssertEqual(space, 9)
            var s = SFSheet()
            XCTAssertTrue(sf_sheet(app, &s))
            r.load(sheet: s)
            sf_seek(app, 100)
            var p = SFPlayState(), reading = SFReading()
            for t in [1.0, 2, 3] { sf_update(app, t, 0) } // it has arrived
            XCTAssertTrue(sf_play_state(app, &p) && sf_reading(app, &reading))
            XCTAssertTrue(reading.cursor)
            let picture = try draw(r, size) {
                r.render(ReadFrame(size: size, space: CGFloat(space), reading: reading, tick: p.tick), to: $0)
            }
            try picture.save(paged ? "read-page" : "read-scroll")
            // Lines from top to bottom, and the red cursor where the engine says
            for y in stride(from: 0, to: 1400, by: 350) {
                let part = CGRect(x: 0, y: y, width: 1000, height: 350)
                XCTAssertGreaterThan(picture.count(part) { r, g, b in r > 200 && g > 200 && b > 200 }, 1500, "\(y)")
            }
            let x = CGFloat(reading.cursor_x * space), top = CGFloat(reading.cursor_top * space)
            let height = CGFloat((reading.cursor_bottom - reading.cursor_top) * space)
            let line = picture.count(CGRect(x: x - 3, y: top, width: 6, height: height)) { r, g, b in r > 180 && g < 130 && b < 130 }
            XCTAssertGreaterThan(line, Int(height / 2))
        }
        sf_read_close(app)
        var reading = SFReading()
        XCTAssertFalse(sf_reading(app, &reading))
    }

    func testEveryKindOfMarkIsDrawn() throws {
        // Trill, mordents, turn, fermata, arpeggio, fingers
        try drawMarks("marks", [0xE566, 0xE56C, 0xE56D, 0xE567, 0xE4C0, 0xEAA9, 0xED11, 0xED15])
    }

    func testDynamicsAndWordsAreDrawn() throws {
        // p, mp, f, and the letters of "cresc."
        try drawMarks("dynamics", Set([0xE520, 0xE52C, 0xE522] + "cres.".unicodeScalars.map(\.value)))
    }

    func testPedalMarksAndHeadingsAreDrawn() throws {
        // Ped. and the star, "rit.", and "Lento" in bold
        let letters = "rit.".unicodeScalars.map(\.value) + "Lento".unicodeScalars.map { $0.value + MusicFont.bold }
        try drawMarks("words", Set([0xE650, 0xE655] + letters))
    }

    private func drawMarks(_ name: String, _ glyphs: Set<UInt32>) throws {
        let r = try renderer()
        let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../tests/data/\(name).musicxml").standardizedFileURL
        var new = false
        let index = sf_library_import(app, file.path, &new, nil)
        XCTAssertGreaterThanOrEqual(index, 0)
        XCTAssertTrue(sf_open(app, Int(index)))
        var g = SFGeometry()
        XCTAssertTrue(sf_geometry(app, &g))
        var drawn = Set<UInt32>()
        for p in UnsafeBufferPointer(start: g.prims, count: g.prim_count) where p.flags & 3 == 0 {
            XCTAssertNotNil(MusicFont.index[p.glyph], String(p.glyph, radix: 16))
            drawn.insert(p.glyph)
        }
        XCTAssertTrue(drawn.isSuperset(of: glyphs), "\(glyphs.subtracting(drawn))")
        r.load(g)
        let size = CGSize(width: 1500, height: 500)
        XCTAssertEqual(sf_read_layout(app, 1500, 500, 14, false), 14)
        var s = SFSheet(), reading = SFReading()
        XCTAssertTrue(sf_sheet(app, &s) && sf_reading(app, &reading))
        r.load(sheet: s)
        let picture = try draw(r, size) {
            r.render(ReadFrame(size: size, space: 14, reading: reading, tick: 0), to: $0)
        }
        try picture.save(name)
        sf_read_close(app)
    }

    func testFreePlayShowsNotes() throws {
        let r = try renderer()
        sf_open_free_play(app)
        r.load(nil)
        sf_press(app, 61, 90, 10)
        sf_press(app, 48, 90, 10.5)
        sf_release(app, 48, 11)
        let layout = StageLayout(points: CGSize(width: 1000, height: 700), scale: 2, free: true)
        var f = StageFrame(layout: layout, keyboard: .hand(width: 1000, base: 48))
        var g = SFLiveGeometry()
        XCTAssertTrue(sf_live_geometry(app, 11.5, 10, 4, &g))
        f.live = g
        f.typingBase = 48
        sf_keys(app, &f.keys)
        let p = try draw(r, f)
        try p.save("free")
        XCTAssertGreaterThan(p.count(layout.staff) { r, _, b in b > r + 60 }, 300)
        XCTAssertGreaterThan(p.count(layout.fall) { r, _, b in r > b + 60 }, 2000)
        XCTAssertGreaterThan(p.count(layout.piano) { r, _, b in b > r + 60 }, 2000)
    }

    func testVisibleKeys() {
        XCTAssertEqual(KeyboardView.fit(width: 834, minKey: 11, low: 36, high: 84), KeyboardView(first: 0, count: 52))
        // A narrow window still shows every key of the piece
        for w in stride(from: CGFloat(200), to: 900, by: 50) {
            let k = KeyboardView.fit(width: w, minKey: 11, low: 28, high: 91)
            XCTAssertLessThanOrEqual(k.first, KeyboardView.whiteIndex(28))
            XCTAssertGreaterThan(k.first + k.count, KeyboardView.whiteIndex(91))
            XCTAssertLessThanOrEqual(k.first + k.count, 52)
        }
        for base in stride(from: UInt8(24), through: 84, by: 12) {
            let k = KeyboardView.hand(width: 834, base: base)
            XCTAssertTrue(k.first >= 0 && k.first + k.count <= 52)
        }
        XCTAssertEqual(KeyboardView.whiteIndex(21), 0)
        XCTAssertEqual(KeyboardView.whiteIndex(60), 23)
        XCTAssertEqual(KeyboardView.whiteIndex(108), 51)
    }

    func testStorageFollowsTheInstallation() throws {
        let fm = FileManager.default
        let tail = "Library/Application Support/staveflow"
        let bundle = home.appendingPathComponent("Applications/Staveflow.app")
        try fm.createDirectory(at: bundle, withIntermediateDirectories: true)
        XCTAssertEqual(Storage.shared(bundle: bundle, home: "/var/mobile", custom: nil).map(\.path), ["/var/mobile/" + tail])
        // roothide: a link next to the executable leads to the jailbreak root
        let root = home.appendingPathComponent("jbroot-1A2B")
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        try fm.createSymbolicLink(at: bundle.appendingPathComponent(".jbroot"), withDestinationURL: root)
        XCTAssertEqual(Storage.shared(bundle: bundle, home: "/var/mobile", custom: nil)[0].path,
                       root.resolvingSymlinksInPath().path + "/var/mobile/" + tail)
    }

    func testPhysicalKeysMatchTheTerminalLayout() {
        XCTAssertEqual(RootController.key(.keyboardZ), .char("z"))
        XCTAssertEqual(RootController.key(.keyboard2), .char("2"))
        XCTAssertEqual(RootController.key(.keyboardCloseBracket), .char("]"))
        XCTAssertEqual(RootController.key(.keyboardSpacebar), .space)
        XCTAssertEqual(RootController.key(.keyboardComma), .char(","))
        XCTAssertEqual(RootController.key(.keyboardComma, shift: true), .char("<"))
        XCTAssertNil(RootController.key(.keyboardF5))
        XCTAssertNil(RootController.key(.keyboardTab), "handled as a command")
        XCTAssertEqual(sf_typing_offset(UnicodeScalar("z").value), 0)
        XCTAssertEqual(sf_typing_offset(UnicodeScalar("]").value), 31)
    }
}
