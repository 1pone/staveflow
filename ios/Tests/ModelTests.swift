import AVFoundation
import CoreMIDI
import MediaPlayer
import StaveflowCore
import SwiftUI
import UniformTypeIdentifiers
import XCTest
@testable import Staveflow

final class ModelTests: XCTestCase {
    private var model: AppModel!

    override func setUpWithError() throws {
        model = try AppModel()
    }

    private func eventually(_ what: String, within seconds: Double = 3, until done: () -> Bool) {
        let end = Date() + seconds
        while !done(), Date() < end { RunLoop.main.run(until: Date() + 0.02) }
        XCTAssertTrue(done(), what)
    }

    private func keys() -> [UInt8] {
        var k = [UInt8](repeating: 0, count: 128)
        sf_keys(model.app, &k)
        return k
    }

    func testImportOpenAndDelete() throws {
        // A one-note MIDI file: format 0, 480 ticks per quarter
        let track: [UInt8] = [0, 0x90, 60, 90, 0x87, 0x40, 0x80, 60, 0, 0, 0xFF, 0x2F, 0]
        let bytes: [UInt8] = Array("MThd".utf8) + [0, 0, 0, 6, 0, 0, 0, 1, 1, 0xE0]
            + Array("MTrk".utf8) + [0, 0, 0, UInt8(track.count)] + track
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("测试 \(UUID().uuidString).mid")
        try Data(bytes).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let before = model.pieces.count
        model.openFile(url)
        XCTAssertEqual(model.screen, .play)
        XCTAssertEqual(model.pieces.count, before + 1)
        XCTAssertTrue(model.pieces[before].imported)
        // Still there after a restart
        let again = try AppModel()
        XCTAssertEqual(again.pieces.count, before + 1)
        model.close()
        XCTAssertEqual(model.rows[model.selected], .piece(before))
        model.delete(.piece(before))
        XCTAssertEqual(model.pieces.count, before)

        try Data("not a score".utf8).write(to: url)
        XCTAssertNil(model.importFile(url))
        XCTAssertEqual(model.toast?.bad, true)
    }

    func testLibraryIsArrangedAndSearched() throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        setenv("STAVEFLOW_HOME", home.path, 1)
        defer {
            unsetenv("STAVEFLOW_HOME")
            try? FileManager.default.removeItem(at: home)
        }
        model = try AppModel()
        XCTAssertEqual(model.rows, (0..<5).map { .piece($0) })

        // A folder made while editing
        XCTAssertNil(model.savePiece(3, title: "Rag", composer: "", level: 2, folder: "散拍"))
        XCTAssertEqual(model.rows, [.folder(0), .piece(0), .piece(1), .piece(2), .piece(4)])
        XCTAssertEqual(model.pieces[3].title, "Rag")
        XCTAssertEqual(model.pieces[3].level, 2)
        XCTAssertNotNil(model.saveFolder(-1, name: "散拍"))
        XCTAssertNil(model.saveFolder(-1, name: "Bach"))
        XCTAssertEqual(model.folders, ["Bach", "散拍"])
        XCTAssertEqual(model.pieces[3].folder, 1)

        // The keyboard: into the folder, rename it, back out
        XCTAssertTrue(model.keyDown(.home, code: 1) && model.keyDown(.down, code: 1) && model.keyDown(.enter, code: 1))
        XCTAssertEqual(model.folder, 1)
        XCTAssertEqual(model.rows, [.piece(3)])
        XCTAssertNil(model.saveFolder(1, name: "Aaron"))
        XCTAssertEqual(model.folder, 0)
        XCTAssertEqual(model.rows, [.piece(3)])

        // Opening a piece from elsewhere shows where it is
        model.open(3)
        model.close()
        XCTAssertEqual(model.folder, 0)
        XCTAssertTrue(model.keyDown(.escape, code: 1))
        XCTAssertNil(model.folder)
        XCTAssertFalse(model.keyDown(.escape, code: 1))

        model.search("CHÓPIN")
        XCTAssertEqual(model.rows, [.piece(4)])
        model.search("aaron")
        XCTAssertEqual(model.rows, [.piece(3)])
        model.search("zzz")
        XCTAssertEqual(model.rows, [])
        for k in [AppModel.Key.up, .down, .pageUp, .pageDown, .home, .end, .enter, .char("e"), .char("d")] {
            XCTAssertTrue(model.keyDown(k, code: 1))
        }
        XCTAssertNil(model.editing)
        XCTAssertNil(model.confirmDelete)
        model.search("")

        // Built-in pieces can go and come back, folders leave their pieces
        model.delete(.piece(0))
        XCTAssertEqual(model.pieces.count, 4)
        XCTAssertEqual(model.hidden, 1)
        XCTAssertEqual(try AppModel().pieces.count, 4)
        model.restoreBuiltins()
        XCTAssertEqual(model.pieces.count, 5)
        XCTAssertEqual(model.hidden, 0)
        model.openFolder(0)
        model.delete(.folder(0))
        XCTAssertNil(model.folder)
        XCTAssertEqual(model.folders, ["Bach"])
        XCTAssertEqual(model.rows.count, 6)
        for i in model.pieces.indices.reversed() { model.delete(.piece(i)) }
        XCTAssertEqual(model.rows, [.folder(0)])
    }

    func testSoundsAreDownloadedImportedAndDeleted() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        setenv("STAVEFLOW_SOUNDS_URL", dir.absoluteString, 1)
        defer {
            unsetenv("STAVEFLOW_SOUNDS_URL")
            try? FileManager.default.removeItem(at: dir)
        }
        model = try AppModel()
        // Whatever an earlier run left behind
        for s in model.sounds.reversed() where s.path != nil && s.ready {
            model.delete(s)
            eventually("idle") { model.soundJob == nil }
        }
        XCTAssertEqual(model.sounds.map(\.ready), [true, false, false])
        let c5 = model.sounds[1]
        let url = try XCTUnwrap(c5.url)

        model.use(c5)
        eventually("a missing file is reported") { model.soundJob == nil }
        XCTAssertEqual(model.toast?.bad, true)
        XCTAssertTrue(model.sounds[0].current)

        // Another soundfont, padded to the size in the catalogue, stands in for the download
        let piano = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../assets/soundfont/UprightPianoKW-small.sf2").standardizedFileURL
        try FileManager.default.copyItem(at: piano, to: url)
        let f = try FileHandle(forWritingTo: url)
        try f.truncate(atOffset: UInt64(c5.bytes))
        try f.close()
        model.use(c5)
        XCTAssertNotNil(model.soundJob)
        eventually("downloaded and in use", within: 30) { model.soundJob == nil && model.sounds[1].current }
        XCTAssertEqual(model.toast?.bad, false)

        model.importFile(piano)
        eventually("imported", within: 10) { model.sounds.count == 4 && model.sounds[3].current }
        XCTAssertEqual(try AppModel().sounds.map(\.current), [false, false, false, true], "remembered")
        let bad = dir.appendingPathComponent("bad.sf2")
        try Data("RIFF".utf8).write(to: bad)
        model.importFile(bad)
        eventually("a broken file is refused") { model.soundJob == nil }
        XCTAssertEqual(model.toast?.bad, true)
        XCTAssertTrue(model.sounds[3].current)

        model.delete(model.sounds[3])
        eventually("back to the built-in sound") { model.soundJob == nil && model.sounds[0].current }
        model.delete(model.sounds[1])
        XCTAssertEqual(model.sounds.map(\.ready), [true, false, false])
    }

    func testOfficialPiecesAreFoundAndDownloaded() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let file = dir.appendingPathComponent("scores/chopin/nocturnes/op-09-no-2.mxl")
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        setenv("STAVEFLOW_SCORES_URL", dir.absoluteString, 1)
        try? FileManager.default.removeItem(atPath: model.home + "/official.tsv")
        defer {
            unsetenv("STAVEFLOW_SCORES_URL")
            try? FileManager.default.removeItem(at: dir)
            try? FileManager.default.removeItem(atPath: model.home + "/official.tsv")
        }
        model = try AppModel()
        // Whatever an earlier run left behind
        for i in model.pieces.indices.reversed() where model.pieces[i].imported { model.delete(.piece(i)) }
        for i in model.folders.indices.reversed() { model.delete(.folder(i)) }

        model.openOfficial()
        eventually("no list yet") { !model.officialLoading }
        XCTAssertNotNil(model.officialProblem)

        let score = try Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../assets/scores/minuet-in-g.mxl").standardizedFileURL)
        let index = "path\tbytes\ttitle\tcomposer\tcollection\tlevel\tlicense\tcredit\n"
            + "scores/chopin/nocturnes/op-09-no-2.mxl\t\(score.count)\tNocturne, Op. 9 No. 2\tFrédéric Chopin\tNocturnes\t4\tCC BY 4.0\tSomebody\n"
        try Data(index.utf8).write(to: dir.appendingPathComponent("index.tsv"))
        model.loadOfficial()
        eventually("the list") { model.official.count == 1 }
        XCTAssertNil(model.officialProblem)
        model.officialQuery = "2 9"
        XCTAssertTrue(model.foundOfficial.isEmpty)
        model.officialQuery = "frederic op9 no2"
        let p = try XCTUnwrap(model.foundOfficial.first)
        XCTAssertNil(p.piece)
        XCTAssertEqual(p.license, "CC BY 4.0")

        let before = model.pieces.count
        for data in [nil, score.dropLast()] { // missing, cut short
            try data?.write(to: file)
            model.take(p)
            eventually("refused") { model.officialJob == nil }
            XCTAssertEqual(model.toast?.bad, true)
            XCTAssertEqual(model.pieces.count, before)
        }
        try score.write(to: file)
        model.take(p)
        eventually("downloaded") { model.officialJob == nil }
        XCTAssertEqual(model.pieces.last?.title, "Nocturne, Op. 9 No. 2")
        XCTAssertEqual(model.folders, ["Frédéric Chopin"])
        XCTAssertEqual(model.folder, 0)
        XCTAssertEqual(model.official[0].piece, before)

        // Chosen again it opens; the list is there without a network
        try FileManager.default.removeItem(at: dir)
        model.take(model.official[0])
        XCTAssertEqual(model.screen, .play)
        XCTAssertFalse(model.browsing)
        model.close()
        let again = try AppModel()
        again.openOfficial()
        XCTAssertEqual(again.official.first?.piece, before)
        eventually("still the old list") { again.officialProblem != nil }
        XCTAssertEqual(again.official.count, 1)
        model.delete(.piece(before))
        model.delete(.folder(0))
    }

    func testMIDIKeyboardPlaysAndUnplugs() throws {
        var client = MIDIClientRef(), source = MIDIEndpointRef()
        MIDIClientCreateWithBlock("Test" as CFString, &client, nil)
        defer { MIDIClientDispose(client) }
        XCTAssertEqual(MIDISourceCreateWithProtocol(client, "Virtual Keyboard" as CFString, ._1_0, &source), noErr)
        eventually("the keyboard is found while the app runs") { model.devices.contains("Virtual Keyboard") }
        model.open(0)
        func send(_ words: [UInt32]) {
            var list = MIDIEventList()
            let p = MIDIEventListInit(&list, ._1_0)
            _ = MIDIEventListAdd(&list, MemoryLayout<MIDIEventList>.size, p, 0, words.count, words)
            MIDIReceivedEventList(source, &list)
        }
        send([0x2090_4864, 0x2090_4C50]) // two notes in one packet
        eventually("both notes are shown in green") { keys()[72] == 3 && keys()[76] == 3 }
        send([0x2080_4800])
        eventually("released") { keys()[72] == 0 && keys()[76] == 3 }
        MIDIEndpointDispose(source)
        eventually("unplugging releases what was held") { keys()[76] == 0 && !model.devices.contains("Virtual Keyboard") }
        model.close()
    }

    /// The switch is there with a keyboard only; then the cursor and the pages go where it plays.
    func testTheScoreFollowsAMIDIKeyboard() throws {
        var client = MIDIClientRef(), source = MIDIEndpointRef()
        MIDIClientCreateWithBlock("Test" as CFString, &client, nil)
        defer { MIDIClientDispose(client) }
        XCTAssertEqual(MIDISourceCreateWithProtocol(client, "Virtual Keyboard" as CFString, ._1_0, &source), noErr)
        eventually("the keyboard is found") { model.devices.contains("Virtual Keyboard") }
        if model.listening { model.toggleListening() }
        defer { if model.listening { model.toggleListening() } }
        model.setPaged(true)
        model.open(2)
        XCTAssertTrue(model.keyDown(.char("f"), code: 1))
        let view = ReaderView(model: model, renderer: try XCTUnwrap(Stage.renderer))
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 170))
        view.frame = window.bounds
        window.addSubview(view)
        window.isHidden = false
        view.layoutIfNeeded()
        view.arrange()
        model.changed()
        func play(_ notes: [UInt32]) {
            for k in notes {
                var list = MIDIEventList()
                let p = MIDIEventListInit(&list, ._1_0), words: [UInt32] = [0x2090_0050 | k << 8, 0x2080_0000 | k << 8]
                _ = MIDIEventListAdd(&list, MemoryLayout<MIDIEventList>.size, p, 0, words.count, words)
                MIDIReceivedEventList(source, &list)
                RunLoop.main.run(until: Date() + 0.12)
            }
        }
        let bars: [[UInt32]] = [[74, 67, 69, 71, 72], [74, 67, 67], [76, 72, 74, 76, 78], [79, 67, 67],
                                [72, 74, 72, 71, 69], [71, 72, 71, 69, 67]]
        play(bars[0] + bars[1])
        XCTAssertEqual(model.play.measure, 0, "off until it is switched on")
        XCTAssertTrue(model.keyDown(.char("k"), code: 1))
        for (i, notes) in bars.enumerated() {
            play(notes)
            eventually("bar \(i)") { model.play.measure == i }
        }
        XCTAssertGreaterThan(model.read.page, 0, "the pages were turned")
        // The next note stands out; a wrong note is marked
        var r = SFReading()
        XCTAssertTrue(sf_reading(model.app, &r))
        XCTAssertTrue(r.ahead && r.slip_count == 0)
        play([68])
        XCTAssertTrue(sf_reading(model.app, &r))
        XCTAssertGreaterThan(r.slip_count, 0)
        // How the switch looks, from the smallest screen to an iPad
        for width in [320, 375, 834] {
            let host = UIHostingController(rootView: ReadView(model: model))
            host.overrideUserInterfaceStyle = .dark
            window = UIWindow(frame: CGRect(x: 0, y: 0, width: width, height: 300))
            window.windowScene = UIApplication.shared.connectedScenes.first as? UIWindowScene
            window.rootViewController = host
            window.isHidden = false
            RunLoop.main.run(until: Date() + 0.3)
            guard let dir = ProcessInfo.processInfo.environment["RENDER_OUT"] else { continue }
            let picture = UIGraphicsImageRenderer(bounds: window.bounds).pngData { _ in
                window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
            }
            try picture.write(to: URL(fileURLWithPath: dir).appendingPathComponent("listen-\(width).png"))
        }
        XCTAssertTrue(try AppModel().listening, "remembered")
        MIDIEndpointDispose(source)
        model.close()
    }

    private final class Finger: UITouch {
        var at = CGPoint.zero
        override func location(in view: UIView?) -> CGPoint { at }
    }

    private var window: UIWindow!

    private func stage() throws -> StageView {
        let stage = StageView(model: model, renderer: try XCTUnwrap(Stage.renderer))
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: 1000, height: 700))
        stage.frame = window.bounds
        window.addSubview(stage)
        window.isHidden = false
        stage.layoutIfNeeded()
        RunLoop.main.run(until: Date() + 0.2) // a frame, which settles the visible keys
        return stage
    }

    private func finger(_ x: CGFloat, _ y: CGFloat) -> Finger {
        let f = Finger()
        f.at = CGPoint(x: x, y: y)
        return f
    }

    func testTapDragAndPinch() throws {
        model.open(3)
        let stage = try stage()
        var a = finger(700, 100)
        stage.touchesBegan([a], with: nil)
        stage.touchesEnded([a], with: nil)
        XCTAssertTrue(model.play.playing, "a tap starts playback")

        a = finger(700, 100)
        stage.touchesBegan([a], with: nil)
        for x in stride(from: CGFloat(690), through: 200, by: -10) {
            a.at.x = x
            stage.touchesMoved([a], with: nil)
        }
        XCTAssertFalse(model.play.playing, "suspended while dragging")
        stage.touchesEnded([a], with: nil)
        XCTAssertTrue(model.play.playing, "and goes on afterwards")
        RunLoop.main.run(until: Date() + 0.1)
        XCTAssertGreaterThan(model.play.measure, 0)

        // One finger on the staff, one on the waterfall; twice as far apart shows half the time
        a = finger(500, 250)
        let b = finger(500, 350)
        stage.touchesBegan([a], with: nil)
        stage.touchesBegan([b], with: nil)
        (a.at.y, b.at.y) = (200, 400)
        stage.touchesMoved([a, b], with: nil)
        stage.touchesEnded([a, b], with: nil)
        RunLoop.main.run(until: Date() + 0.1)
        XCTAssertEqual(model.play.window, 1.5, accuracy: 0.01)
        XCTAssertTrue(model.play.playing, "a pinch is not a tap")
        model.close()
    }

    func testReadingTheScore() throws {
        model.setPaged(true)
        model.setZoom(1)
        defer { model.setPaged(true); model.setZoom(1) }
        model.open(4)
        XCTAssertTrue(model.keyDown(.char("f"), code: 1))
        XCTAssertTrue(model.reading)
        XCTAssertTrue(UIApplication.shared.isIdleTimerDisabled, "the score stays lit")
        let view = ReaderView(model: model, renderer: try XCTUnwrap(Stage.renderer))
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
        view.frame = window.bounds
        window.addSubview(view)
        window.isHidden = false
        func settle(_ s: Double = 0.1) {
            view.layoutIfNeeded()
            view.arrange()
            model.changed()
            RunLoop.main.run(until: Date() + s)
        }
        func tap(_ x: CGFloat, _ y: CGFloat) {
            let f = finger(x, y)
            view.touchesBegan([f], with: nil)
            view.touchesEnded([f], with: nil)
        }
        func swipe(_ from: CGPoint, _ d: CGVector) {
            let f = finger(from.x, from.y)
            view.touchesBegan([f], with: nil)
            for _ in 0..<10 {
                f.at.x += d.dx / 10
                f.at.y += d.dy / 10
                view.touchesMoved([f], with: nil)
            }
            view.touchesEnded([f], with: nil)
        }
        func reading() -> SFReading {
            var r = SFReading()
            XCTAssertTrue(sf_reading(model.app, &r))
            return r
        }
        settle()
        let pages = model.read.pages
        XCTAssertGreaterThan(pages, 3)

        // Pages: the edges, a swipe and the keys turn them, and the music does not pull them back
        tap(790, 300)
        settle()
        XCTAssertEqual(model.read.page, 1)
        XCTAssertFalse(model.read.following)
        swipe(CGPoint(x: 500, y: 300), CGVector(dx: -200, dy: 10))
        settle()
        XCTAssertEqual(model.read.page, 2)
        tap(5, 300)
        XCTAssertTrue(model.keyDown(.pageUp, code: 1) && model.keyDown(.right, code: 1))
        settle(0.5)
        XCTAssertEqual(model.read.page, 1)
        XCTAssertEqual(model.play.measure, 0, "the piece itself has not moved")
        // A tap on the notes goes there
        tap(400, 100)
        settle()
        XCTAssertGreaterThan(model.play.measure, 4)
        XCTAssertTrue(model.read.following)
        XCTAssertEqual(model.read.page, 1)
        tap(790, 300)
        XCTAssertTrue(model.keyDown(.enter, code: 1))
        settle()
        XCTAssertEqual(model.read.page, 1)

        // Two fingers; the page still has the measure that is played
        let measure = model.play.measure
        let (a, b) = (finger(300, 300), finger(500, 300))
        view.touchesBegan([a], with: nil)
        view.touchesBegan([b], with: nil)
        (a.at.x, b.at.x) = (250, 550)
        view.touchesMoved([a, b], with: nil)
        view.touchesEnded([a, b], with: nil)
        settle(0.5)
        XCTAssertEqual(model.readZoom, 1.5, accuracy: 0.01)
        XCTAssertEqual(model.readSize, 1.5, accuracy: 0.1)
        XCTAssertGreaterThan(model.read.pages, pages)
        XCTAssertTrue(reading().cursor)
        XCTAssertEqual(model.play.measure, measure)
        XCTAssertTrue(model.keyDown(.char("["), code: 1))
        XCTAssertLessThan(model.readZoom, 1.45)

        // The strip: the line that is played stays where it is, a finger moves it
        XCTAssertTrue(model.keyDown(.char("v"), code: 1))
        settle(0.5)
        XCTAssertFalse(model.readPaged)
        let top = reading().cursor_top
        for _ in 0..<12 { XCTAssertTrue(model.keyDown(.char("."), code: 1)) }
        settle(0.5)
        XCTAssertEqual(reading().cursor_top, top, accuracy: 0.01)
        swipe(CGPoint(x: 400, y: 500), CGVector(dx: 0, dy: -300))
        settle()
        XCTAssertFalse(model.read.following)
        XCTAssertTrue(!reading().cursor || reading().cursor_top < top - 5)
        XCTAssertTrue(model.keyDown(.space, code: 1))
        settle(0.5)
        XCTAssertTrue(model.read.following, "playing goes back to the cursor")
        XCTAssertEqual(reading().cursor_top, top, accuracy: 0.01)
        XCTAssertTrue(model.keyDown(.char("<"), code: 1))
        XCTAssertEqual(model.play.speed, 95)

        // Out of the score first, then out of the piece; how it was read is remembered
        XCTAssertTrue(model.keyDown(.escape, code: 1))
        XCTAssertFalse(model.reading)
        XCTAssertEqual(model.screen, .play)
        XCTAssertFalse(try AppModel().readPaged)
        XCTAssertTrue(model.keyDown(.escape, code: 1))
        XCTAssertEqual(model.screen, .library)
    }

    func testChordAndSlideWithSeveralFingers() throws {
        model.openFree()
        let stage = try stage()
        // Twenty white keys of 50 points, starting at C3
        let fingers = [0, 2, 4].map { finger(25 + 50 * $0, 690) }
        stage.touchesBegan(Set(fingers), with: nil)
        XCTAssertEqual(keys().indices.filter { keys()[$0] != 0 }, [48, 52, 55])
        fingers[2].at.x += 50
        stage.touchesMoved([fingers[2]], with: nil)
        XCTAssertEqual(keys().indices.filter { keys()[$0] != 0 }, [48, 52, 57])
        // A black key, higher up
        fingers[2].at = CGPoint(x: 50, y: 480)
        stage.touchesMoved([fingers[2]], with: nil)
        XCTAssertEqual(keys().indices.filter { keys()[$0] != 0 }, [48, 49, 52])
        stage.touchesEnded(Set(fingers[..<2]), with: nil)
        stage.touchesCancelled([fingers[2]], with: nil)
        XCTAssertEqual(keys(), [UInt8](repeating: 0, count: 128))
        model.close()
    }

    /// The real audio path: the system calls the engine, and the position moves with it.
    func testAudioOutputRunsTheClock() throws {
        model.activate()
        model.open(2)
        model.setPlaying(true)
        let t0 = CACurrentMediaTime()
        var positions: [Double] = []
        while CACurrentMediaTime() - t0 < 2 {
            RunLoop.main.run(until: Date() + 0.02)
            _ = model.advance(to: CACurrentMediaTime())
            var s = SFPlayState()
            sf_play_state(model.app, &s)
            positions.append(s.pos)
        }
        let last = try XCTUnwrap(positions.last)
        XCTAssertGreaterThan(last, 1.5, "started late or not at all")
        XCTAssertLessThan(last, 2.05)
        XCTAssertEqual(positions, positions.sorted(), "never moves backwards")
        model.obey(.pause)
        XCTAssertFalse(model.play.playing)
        model.close()
    }

    /// Like a music player: on in the background, shown and controlled by the system.
    func testPlaysOnInTheBackground() throws {
        func info(_ k: String) -> Any? { MPNowPlayingInfoCenter.default().nowPlayingInfo?[k] }
        func rate() -> Double? { info(MPNowPlayingInfoPropertyPlaybackRate) as? Double }
        func told() -> Double { info(MPNowPlayingInfoPropertyElapsedPlaybackTime) as? Double ?? -1 }
        model.activate()
        model.open(1)
        XCTAssertNil(MPNowPlayingInfoCenter.default().nowPlayingInfo, "nothing was played yet")
        model.setPlaying(true)
        XCTAssertEqual(info(MPMediaItemPropertyTitle) as? String, model.pieces[1].title)
        XCTAssertEqual(info(MPMediaItemPropertyPlaybackDuration) as? Double, model.play.end)
        XCTAssertNotNil(info(MPMediaItemPropertyArtwork))
        model.setSpeed(120)
        XCTAssertEqual(rate(), 1.2)

        model.resign()
        model.enterBackground()
        let from = model.clock.pos
        eventually("moves on without frames") { self.model.clock.pos > from + 1 }
        XCTAssertTrue(model.play.playing)
        XCTAssertLessThan(told(), 0.5, "the system counts by itself")

        // Paused from outside: the sound stops a little later, and comes back
        XCTAssertTrue(model.obey(.toggle))
        XCTAssertFalse(model.play.playing)
        XCTAssertEqual(rate(), 0)
        XCTAssertEqual(told(), model.clock.pos, accuracy: 0.11)
        XCTAssertTrue(model.audio.running)
        eventually("silent") { !self.model.audio.running }
        XCTAssertTrue(model.obey(.seek(10)))
        XCTAssertEqual(told(), 10)
        XCTAssertTrue(model.obey(.play))
        eventually("plays from there") { self.model.clock.pos > 10.5 }

        // Other pieces, as this one: playing or not
        XCTAssertTrue(model.obey(.next))
        XCTAssertEqual(info(MPMediaItemPropertyTitle) as? String, model.pieces[2].title)
        XCTAssertTrue(model.play.playing)
        eventually("the next one sounds") { self.model.clock.pos > 0.3 && self.model.clock.pos < 3 }
        XCTAssertTrue(model.obey(.pause) && model.obey(.seek(5)) && model.obey(.previous))
        XCTAssertEqual(model.clock.pos, 0)
        XCTAssertEqual(model.play.title, model.pieces[2].title, "back to the start first")
        for _ in 0..<3 { XCTAssertTrue(model.obey(.previous)) }
        XCTAssertEqual(info(MPMediaItemPropertyTitle) as? String, model.pieces.last?.title, "round the corner")
        XCTAssertFalse(model.play.playing)

        // To the end
        XCTAssertTrue(model.obey(.seek(model.play.end - 0.5)) && model.obey(.play))
        eventually("ends by itself") { !self.model.play.playing }
        XCTAssertEqual(rate(), 0)
        XCTAssertEqual(told(), model.play.end, accuracy: 0.1)
        XCTAssertTrue(model.audio.running, "rings out")

        model.enterForeground()
        model.activate()
        XCTAssertTrue(model.audio.running)
        model.close()
        XCTAssertNil(MPNowPlayingInfoCenter.default().nowPlayingInfo)
        XCTAssertFalse(model.obey(.play))
        model.enterBackground()
        XCTAssertFalse(model.audio.running, "other apps have the sound again")
        XCTAssertFalse(model.inBackground)
    }

    /// The system's player would take the keys away from the app.
    func testPlayerWaitsWithKeyboard() {
        func shown() -> Bool { MPNowPlayingInfoCenter.default().nowPlayingInfo != nil }
        model.activate()
        model.open(1)
        model.setPlaying(true)
        XCTAssertTrue(shown())
        model.hasKeyboard = true
        XCTAssertFalse(shown())
        model.changed()
        XCTAssertFalse(shown())
        model.resign()
        XCTAssertTrue(shown())
        XCTAssertTrue(model.obey(.pause))
        model.activate()
        XCTAssertFalse(shown())
        model.setPlaying(true)
        model.hasKeyboard = false
        model.changed()
        XCTAssertTrue(shown())
        model.close()
    }

    /// A call, and headphones that are pulled out.
    func testInterruptions() throws {
        func post(_ n: Notification.Name, _ u: [String: Any]) {
            NotificationCenter.default.post(name: n, object: AVAudioSession.sharedInstance(), userInfo: u)
            RunLoop.main.run(until: Date() + 0.1)
        }
        func call(_ type: AVAudioSession.InterruptionType, _ more: [String: Any] = [:]) {
            post(AVAudioSession.interruptionNotification, [AVAudioSessionInterruptionTypeKey: type.rawValue].merging(more) { $1 })
        }
        let resume = [AVAudioSessionInterruptionOptionKey: AVAudioSession.InterruptionOptions.shouldResume.rawValue]
        model.activate()
        model.open(4)
        model.setPlaying(true)
        model.resign()
        model.enterBackground()
        call(.began)
        XCTAssertFalse(model.play.playing)
        RunLoop.main.run(until: Date() + 1)
        call(.ended, resume)
        XCTAssertTrue(model.play.playing, "goes on after the call")
        call(.began)
        call(.ended)
        XCTAssertFalse(model.play.playing, "not asked to go on")

        model.setPlaying(true)
        call(.began)
        model.setPlaying(false)
        call(.ended, resume)
        XCTAssertFalse(model.play.playing, "paused by hand meanwhile")

        model.setPlaying(true)
        call(.began, [AVAudioSessionInterruptionReasonKey: AVAudioSession.InterruptionReason.appWasSuspended.rawValue])
        XCTAssertTrue(model.play.playing, "old news")
        post(AVAudioSession.routeChangeNotification,
             [AVAudioSessionRouteChangeReasonKey: AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue])
        XCTAssertFalse(model.play.playing, "no sound from the speaker instead")
        model.enterForeground()
        model.activate()
        model.close()
    }

    func testFileTypesBelongToTheApp() {
        XCTAssertEqual(UTType(filenameExtension: "mxl")?.identifier, "com.recordare.musicxml")
        XCTAssertEqual(UTType(filenameExtension: "mid"), .midi)
        let types = (Bundle.main.infoDictionary?["CFBundleDocumentTypes"] as? [[String: Any]])?
            .flatMap { $0["LSItemContentTypes"] as? [String] ?? [] } ?? []
        for e in ["mid", "midi", "musicxml", "xml", "mxl", "sf2"] {
            XCTAssertTrue(types.contains(UTType(filenameExtension: e)?.identifier ?? "-"), e)
        }
    }

    /// Split View and phones. Only checks that nothing crashes: the pictures are for looking at.
    func testNarrowWindows() throws {
        for (name, size) in [("split", CGSize(width: 320, height: 1100)), ("half", CGSize(width: 590, height: 800)),
                             ("phone", CGSize(width: 667, height: 375))] {
            for screen in ["library", "play", "folded", "read", "free"] {
                switch screen {
                case "play", "folded": model.open(4)
                case "read": model.openReader()
                case "free": model.openFree()
                default: model.close()
                }
                model.folded = screen == "folded"
                let host = UIHostingController(rootView: RootView(model: model))
                let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
                let w = UIWindow(windowScene: scene)
                w.frame = CGRect(origin: .zero, size: size)
                w.overrideUserInterfaceStyle = .dark
                w.rootViewController = host
                w.isHidden = false
                defer { w.rootViewController = nil } // or it lays out the score for its own size
                RunLoop.main.run(until: Date() + 0.15)
                guard let dir = ProcessInfo.processInfo.environment["RENDER_OUT"] else { continue }
                let image = UIGraphicsImageRenderer(bounds: w.bounds).image { _ in
                    w.drawHierarchy(in: w.bounds, afterScreenUpdates: true)
                }
                try image.pngData()!.write(to: URL(fileURLWithPath: dir).appendingPathComponent("narrow-\(name)-\(screen).png"))
            }
        }
        model.folded = false
        model.close()
    }
}
