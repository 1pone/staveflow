import XCTest

final class FlowTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launchArguments = ["-lang", "en", "-folded", "no"]
    }

    override func tearDown() { XCUIDevice.shared.orientation = .portrait }

    private func shot(_ name: String) throws {
        guard let dir = ProcessInfo.processInfo.environment["RENDER_OUT"] else { return }
        try XCUIScreen.main.screenshot().pngRepresentation
            .write(to: URL(fileURLWithPath: dir).appendingPathComponent("ui-\(name).png"))
    }

    private func measure() -> Int {
        let s = app.buttons["measure"].label // "Measure 3/77"
        return Int(s.split(separator: " ").last?.split(separator: "/").first ?? "") ?? -1
    }

    func testPlaying() throws {
        app.launch() // rotating first makes XCTest lose the launch arguments
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(1) // the rotation
        app.buttons["piece-3"].tap()
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        XCTAssertEqual(measure(), 1)
        for _ in 0..<3 { app.buttons["Next measure"].tap() }
        XCTAssertEqual(measure(), 4)
        app.buttons["Previous measure"].tap()
        XCTAssertEqual(measure(), 3)

        // Loop: start, then end
        app.buttons["loop"].tap()
        app.buttons["Next measure"].tap()
        app.buttons["loop"].tap()
        XCTAssertEqual(app.buttons["loop"].label, "Clear loop")
        app.buttons["Left"].tap()
        XCTAssertTrue(app.buttons["Left muted"].exists)
        app.buttons["More: Speed"].tap()
        XCTAssertTrue(app.staticTexts["105%"].exists || app.buttons.containing(NSPredicate(format: "label CONTAINS '105%'")).count > 0)
        app.buttons["Metronome"].tap()
        app.buttons["play"].tap()
        XCTAssertEqual(app.buttons["play"].label, "Pause")
        sleep(1)
        try shot("play-landscape")
        app.buttons["loop"].tap()

        // A tap on the staff pauses; dragging it moves through the piece
        let stage = app.otherElements["stage"]
        stage.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.2)).tap()
        XCTAssertEqual(app.buttons["play"].label, "Play")
        let before = measure()
        stage.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.2))
            .press(forDuration: 0.05, thenDragTo: stage.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.2)))
        XCTAssertGreaterThan(measure(), before)

        app.buttons["measure"].tap()
        XCTAssertTrue(app.buttons["+8"].waitForExistence(timeout: 3))
        try shot("jump")
        app.buttons["+8"].tap()
        stage.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.9)).tap()
        XCTAssertGreaterThan(measure(), before + 8)
        app.otherElements["progress"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertEqual(Double(measure()), 76, accuracy: 12)
        app.buttons["back"].tap()
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 3))
    }

    func testFoldingTheControls() throws {
        app.launch() // rotating first makes XCTest lose the launch arguments
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(1) // the rotation
        app.buttons["piece-4"].tap()
        XCTAssertTrue(app.buttons["Hide controls"].waitForExistence(timeout: 5))
        let progress = app.otherElements["progress"], stage = app.otherElements["stage"]
        try shot("unfolded")
        app.buttons["Hide controls"].tap()
        XCTAssertTrue(app.buttons["Show controls"].waitForExistence(timeout: 3))
        sleep(1)
        XCTAssertFalse(progress.exists)
        XCTAssertFalse(app.buttons["Metronome"].exists)
        app.buttons["play"].tap()
        XCTAssertEqual(app.buttons["play"].label, "Pause")
        sleep(1)
        try shot("folded")
        app.buttons["play"].tap()
        XCTAssertEqual(app.buttons["play"].label, "Play")
        // The staff still takes a drag
        let before = measure()
        stage.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.2))
            .press(forDuration: 0.05, thenDragTo: stage.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.2)))
        XCTAssertGreaterThan(measure(), before)

        // Remembered for the next piece, and after a restart
        app.buttons["back"].tap()
        app.buttons["piece-0"].tap()
        XCTAssertTrue(app.buttons["Show controls"].waitForExistence(timeout: 3))
        app.terminate()
        app.launchArguments = ["-lang", "en"]
        app.launch()
        app.buttons["piece-4"].tap()
        XCTAssertTrue(app.buttons["Show controls"].waitForExistence(timeout: 5))
        app.buttons["Show controls"].tap()
        XCTAssertTrue(progress.waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons["Hide controls"].exists)
    }

    func testReadingFullScreen() throws {
        app.launch() // rotating first makes XCTest lose the launch arguments
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(1) // the rotation
        app.buttons["piece-4"].tap()
        XCTAssertTrue(app.buttons["read"].waitForExistence(timeout: 5))
        let corner = app.buttons["read"].frame
        app.buttons["read"].tap()
        let reader = app.otherElements["reader"], follow = app.buttons["follow"], paged = app.buttons["paged"]
        XCTAssertTrue(reader.waitForExistence(timeout: 3))
        XCTAssertFalse(app.otherElements["stage"].exists)
        XCTAssertEqual(app.buttons["unread"].frame.midX, corner.midX, accuracy: 1, "the way out is where the way in was")
        XCTAssertEqual(app.buttons["unread"].frame.midY, corner.midY, accuracy: 1)
        func at(_ x: Double, _ y: Double) -> XCUICoordinate { reader.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)) }
        if paged.label.hasPrefix("Scrolling") { paged.tap() }

        // Turning pages does not move the music; the button goes back to it
        at(0.98, 0.5).tap()
        XCTAssertTrue(follow.waitForExistence(timeout: 3))
        at(0.8, 0.5).press(forDuration: 0.05, thenDragTo: at(0.3, 0.5))
        sleep(1)
        try shot("read-turned")
        XCTAssertEqual(measure(), 1)
        follow.tap()
        XCTAssertTrue(follow.waitForNonExistence(within: 3))
        // A tap on the notes starts there
        at(0.98, 0.5).tap()
        sleep(1)
        at(0.5, 0.3).tap()
        XCTAssertGreaterThan(measure(), 1)
        XCTAssertFalse(follow.exists)

        paged.tap()
        XCTAssertTrue(paged.label.hasPrefix("Scrolling"), paged.label)
        app.buttons["play"].tap()
        XCTAssertEqual(app.buttons["play"].label, "Pause")
        at(0.5, 0.8).press(forDuration: 0.05, thenDragTo: at(0.5, 0.2))
        XCTAssertTrue(follow.waitForExistence(timeout: 3), "looking elsewhere while it plays")
        sleep(1)
        XCTAssertTrue(follow.exists)
        try shot("read-scroll")
        follow.tap()
        XCTAssertTrue(follow.waitForNonExistence(within: 3))

        app.buttons["More"].tap()
        XCTAssertTrue(app.sliders["Volume"].waitForExistence(timeout: 3))
        sleep(1)
        try shot("read-more")
        app.buttons["More: Size"].tap()
        if app.buttons["Done"].exists { app.buttons["Done"].tap() } else {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).tap()
        }
        XCTAssertTrue(app.sliders["Volume"].waitForNonExistence(within: 3))
        // Turned: other lines, the same place
        let before = measure()
        XCUIDevice.shared.orientation = .portrait
        sleep(1)
        try shot("read-portrait")
        XCTAssertEqual(Double(measure()), Double(before), accuracy: 3)

        app.buttons["unread"].tap()
        XCTAssertTrue(app.otherElements["stage"].waitForExistence(timeout: 3))
        XCTAssertEqual(app.buttons["play"].label, "Pause", "it plays on")
        // The mode is remembered
        app.buttons["read"].tap()
        XCTAssertTrue(paged.waitForExistence(timeout: 3))
        XCTAssertTrue(paged.label.hasPrefix("Scrolling"), paged.label)
        paged.tap()
        app.buttons["unread"].tap()
        app.buttons["back"].tap()
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 3))
    }

    func testPlayingOnBehindOtherApps() throws {
        app.launch()
        app.buttons["piece-4"].tap()
        XCTAssertTrue(app.buttons["play"].waitForExistence(timeout: 5))
        app.buttons["play"].tap()
        XCUIDevice.shared.press(.home)
        sleep(12)
        app.activate()
        sleep(1) // a tap while the window still grows would miss
        XCTAssertEqual(app.buttons["play"].label, "Pause", "still playing")
        XCTAssertGreaterThan(measure(), 2)
        app.buttons["play"].tap()
        XCTAssertEqual(app.buttons["play"].label, "Play")
        let here = measure()
        XCUIDevice.shared.press(.home)
        sleep(4)
        app.activate()
        sleep(1)
        XCTAssertEqual(app.buttons["play"].label, "Play")
        XCTAssertEqual(measure(), here)
        app.buttons["play"].tap()
        sleep(1)
        XCTAssertEqual(app.buttons["play"].label, "Pause")
        app.buttons["back"].tap()
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 3))
    }

    /// Every small window can be closed again, also on a phone on its side.
    func testSmallWindowsClose() throws {
        app.launch() // rotating first makes XCTest lose the launch arguments
        XCUIDevice.shared.orientation = .landscapeLeft
        func check(_ button: String, shows: XCUIElement, outside: Double, _ name: String) throws {
            app.buttons[button].tap()
            XCTAssertTrue(shows.waitForExistence(timeout: 3), name)
            sleep(1)
            try shot("window-\(name)")
            if app.buttons["Done"].exists { app.buttons["Done"].tap() } else {
                app.coordinate(withNormalizedOffset: CGVector(dx: outside, dy: 0.5)).tap()
            }
            XCTAssertTrue(shows.waitForNonExistence(within: 3), name)
            XCTAssertTrue(app.buttons[button].isHittable, name)
        }
        sleep(1) // the rotation
        app.buttons["piece-3"].tap()
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        try check("measure", shows: app.buttons["+8"], outside: 0.8, "jump")
        // Where there is room these controls are in the bar
        if app.buttons["More"].exists { try check("More", shows: app.sliders["Volume"], outside: 0.2, "play") }
        // Opened upright, then turned: closes by itself
        XCUIDevice.shared.orientation = .portrait
        sleep(1)
        if app.buttons["More"].exists {
            app.buttons["More"].tap()
            XCTAssertTrue(app.sliders["Volume"].waitForExistence(timeout: 3))
            XCUIDevice.shared.orientation = .landscapeLeft
            sleep(2)
            let around = app.otherElements["PopoverDismissRegion"]
            XCTAssertTrue(around.waitForNonExistence(within: 5), "turned")
            // An iPad on its side has room for the volume in the bar, and no "More"
            let phone = app.buttons["More"].exists
            XCTAssertEqual(app.sliders.matching(NSPredicate(format: "label == 'Volume'")).count, phone ? 0 : 1, "turned")
            XCTAssertTrue(app.buttons["play"].isHittable, "turned")
            // and stays closed when turned back
            XCUIDevice.shared.orientation = .portrait
            sleep(2)
            XCTAssertFalse(around.exists, "turned back")
            XCTAssertFalse(app.sliders["Volume"].exists, "turned back")
        }
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(1)
        app.buttons["back"].tap()
        app.buttons["Free play"].tap()
        XCTAssertTrue(app.buttons["Sustain"].waitForExistence(timeout: 5))
        if app.buttons["More"].exists { try check("More", shows: app.sliders["Volume"], outside: 0.2, "free") }
        XCUIDevice.shared.orientation = .portrait
        sleep(1)
        app.buttons["More"].tap()
        XCTAssertTrue(app.sliders["Volume"].waitForExistence(timeout: 3))
        for turn in [UIDeviceOrientation.landscapeLeft, .portrait] {
            XCUIDevice.shared.orientation = turn
            sleep(2)
            XCTAssertFalse(app.otherElements["PopoverDismissRegion"].exists, "free, turned")
        }
        XCTAssertFalse(app.sliders["Volume"].exists, "free, turned back")
    }

    func testFreePlay() throws {
        app.launch() // rotating first makes XCTest lose the launch arguments
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["Free play"].waitForExistence(timeout: 5))
        app.buttons["Free play"].tap()
        let stage = app.otherElements["stage"]
        XCTAssertTrue(stage.waitForExistence(timeout: 5))
        app.buttons["Sustain"].tap()
        for x in [0.1, 0.2, 0.3, 0.42] {
            stage.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.95)).tap()
        }
        // A slide along the keys
        stage.coordinate(withNormalizedOffset: CGVector(dx: 0.45, dy: 0.95))
            .press(forDuration: 0.1, thenDragTo: stage.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.95)))
        try shot("free-landscape")
        XCTAssertTrue(app.buttons["Clear"].isEnabled)
        app.buttons["More: Octave"].tap()
        XCUIDevice.shared.orientation = .portrait
        sleep(1)
        for x in [0.2, 0.5] { stage.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.95)).tap() }
        try shot("free-portrait")
        showClear()
        app.buttons["Clear"].tap()
        XCTAssertFalse(app.buttons["Clear"].isEnabled)
    }

    private func needsKeys() throws {
        guard #available(iOS 17, *) else { throw XCTSkip("the iOS 16 simulator does not deliver keys to the app") }
    }

    /// On a phone held upright it is under "More".
    private func showClear() {
        if !app.buttons["Clear"].exists { app.buttons["More"].tap() }
        XCTAssertTrue(app.buttons["Clear"].waitForExistence(timeout: 3))
    }

    func testArrangingTheLibrary() throws {
        app.launch()
        let search = app.textFields["search"], name = app.textFields["folder-name"]
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        // Whatever an earlier run left behind
        while app.buttons["folder-0"].exists { try delete("folder-0") }
        if app.buttons["restore"].exists { app.buttons["restore"].tap() }

        app.buttons["New folder"].tap()
        XCTAssertTrue(name.waitForExistence(timeout: 3))
        sleep(1)
        name.typeText("Ragtime")
        try shot("folder-new")
        app.buttons["edit-save"].tap()
        XCTAssertTrue(app.buttons["folder-0"].waitForExistence(timeout: 3))

        // Moves a piece
        app.buttons["piece-3"].swipeLeft()
        sleep(1)
        try shot("swipe")
        app.buttons["Edit"].tap()
        XCTAssertTrue(app.textFields["edit-title"].waitForExistence(timeout: 3))
        app.buttons["level-3"].tap()
        XCTAssertTrue(app.buttons["level-3"].isSelected)
        app.buttons["edit-folder"].tap()
        app.buttons["Ragtime"].tap()
        sleep(1)
        try shot("edit")
        app.buttons["edit-save"].tap()
        XCTAssertTrue(app.buttons["piece-3"].waitForNonExistence(within: 3))
        try shot("folders")
        app.buttons["folder-0"].tap()
        XCTAssertTrue(app.buttons["piece-3"].waitForExistence(timeout: 3))
        XCTAssertFalse(app.buttons["piece-0"].exists)
        app.buttons["Rename the folder"].tap()
        XCTAssertTrue(name.waitForExistence(timeout: 3))
        sleep(1)
        name.typeText(" 2\n")
        XCTAssertTrue(app.staticTexts["Ragtime 2"].waitForExistence(timeout: 3))
        try shot("folder")
        app.buttons["back"].tap()

        // Search, and open what was found
        search.tap()
        search.typeText("ragtime")
        XCTAssertTrue(app.buttons["piece-3"].waitForExistence(timeout: 5), "searched for \(search.value ?? "")")
        XCTAssertFalse(app.buttons["piece-0"].exists)
        sleep(1)
        try shot("search")
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(2)
        XCTAssertTrue(app.buttons["piece-3"].isHittable)
        try shot("search-landscape")
        XCUIDevice.shared.orientation = .portrait
        sleep(1)
        app.buttons["piece-3"].tap()
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        // The keys work again after the text field
        if #available(iOS 17, *) {
            app.typeKey(" ", modifierFlags: [])
            XCTAssertEqual(app.buttons["play"].label, "Pause")
        }
        app.buttons["back"].tap()
        XCTAssertTrue(app.buttons["search-clear"].waitForExistence(timeout: 3))
        app.buttons["search-clear"].tap()

        try delete("piece-0")
        XCTAssertTrue(app.buttons["restore"].waitForExistence(timeout: 3))
        try shot("deleted")
        app.buttons["restore"].tap()
        try delete("folder-0")
        XCTAssertTrue(app.buttons["piece-3"].waitForExistence(timeout: 3))
        // Deleting from the sheet
        app.buttons["piece-4"].press(forDuration: 1.2) // the menu has the same
        app.buttons["Edit"].tap()
        XCTAssertTrue(app.buttons["edit-delete"].waitForExistence(timeout: 3))
        app.buttons["edit-delete"].tap()
        app.alerts.buttons["Delete"].tap()
        XCTAssertTrue(app.buttons["piece-4"].waitForNonExistence(within: 3))
        app.buttons["restore"].tap()
        XCTAssertTrue(app.buttons["piece-4"].waitForExistence(timeout: 3))
    }

    /// The letters go into the field, not to the library.
    func testSearchWithTheKeyboard() throws {
        try needsKeys()
        app.launch()
        let search = app.textFields["search"]
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        app.typeKey("/", modifierFlags: [])
        sleep(1)
        try shot("keyboard-search")
        search.typeText("ode")
        XCTAssertEqual(search.value as? String, "ode")
        app.typeKey(.downArrow, modifierFlags: [])
        app.typeKey("\n", modifierFlags: [])
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        // The second piece; a phone held upright has no room for its title
        XCTAssertTrue(app.buttons["measure"].label.hasSuffix("/16"), app.buttons["measure"].label)
        app.typeKey(" ", modifierFlags: [])
        XCTAssertEqual(app.buttons["play"].label, "Pause")

        // Once more after coming back
        app.typeKey("q", modifierFlags: [])
        XCTAssertTrue(app.buttons["search-clear"].waitForExistence(timeout: 3))
        app.buttons["search-clear"].tap()
        sleep(1)
        try shot("keyboard-cleared")
        app.typeKey("/", modifierFlags: [])
        sleep(1)
        try shot("keyboard-again")
        search.typeText("minuet")
        XCTAssertEqual(search.value as? String, "minuet")
    }

    private func delete(_ row: String) throws {
        app.buttons[row].swipeLeft()
        app.buttons["Delete"].tap()
        XCTAssertTrue(app.alerts.buttons["Delete"].waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons[row].exists) // nothing goes before the answer
        app.alerts.buttons["Delete"].tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForNonExistence(within: 3))
    }

    func testChineseLibrary() throws {
        app.launchArguments = ["-lang", "zh"]
        app.launch()
        XCTAssertTrue(app.buttons["自由演奏"].waitForExistence(timeout: 5))
        try shot("library-zh")
        app.buttons["导入"].tap()
        sleep(2)
        try shot("picker")
    }

    func testSounds() throws {
        app.launchArguments += ["-sounds"]
        app.launch()
        XCTAssertTrue(app.buttons["sound-1"].waitForExistence(timeout: 5))
        sleep(1)
        try shot("sounds")
        app.buttons["sound-0"].tap()
        XCTAssertTrue(app.staticTexts["Sound: Upright piano"].waitForExistence(timeout: 5))
        app.buttons["Import an .sf2 soundfont"].tap()
        sleep(2)
        try shot("sounds-picker")
        XCTAssertFalse(app.buttons["sounds-done"].isHittable, "the file picker is open")
    }

    func testOfficialLibrary() throws {
        // A folder stands in for the server
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("official")
        defer { try? FileManager.default.removeItem(at: dir) }
        let score = try Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../assets/scores/minuet-in-g.mxl").standardizedFileURL)
        var index = "path\tbytes\ttitle\ttitle_zh\tcomposer\tcomposer_zh\tcollection\tcollection_zh\tlevel\tlicense\tcredit\n"
        for (op, n) in [(9, 1), (9, 2), (15, 1), (27, 2)] {
            let path = "scores/chopin/nocturnes/op-\(op)-no-\(n).mxl", file = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try score.write(to: file)
            index += "\(path)\t\(score.count)\tNocturne, Op. \(op) No. \(n)\t夜曲 Op. \(op) No. \(n)\tFrédéric Chopin\t肖邦\tNocturnes\t夜曲\t4"
                + "\tCC BY 4.0\tThe Fryderyk Chopin Institute, chopinscores.org\n"
        }
        try Data(index.utf8).write(to: dir.appendingPathComponent("index.tsv"))
        app.launchEnvironment["STAVEFLOW_SCORES_URL"] = dir.absoluteString
        app.launch()
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 5))
        while app.buttons["folder-0"].exists { try delete("folder-0") }
        while app.buttons["piece-5"].exists { try delete("piece-5") }

        app.buttons["Official library"].tap()
        let piece = app.buttons["scores/chopin/nocturnes/op-9-no-2.mxl"], search = app.textFields["official-search"]
        XCTAssertTrue(piece.waitForExistence(timeout: 5))
        XCTAssertTrue(piece.label.contains("CC BY 4.0 · The Fryderyk Chopin Institute"), piece.label)
        sleep(1)
        try shot("official")
        search.tap()
        search.typeText("frederic op9 no2")
        XCTAssertTrue(app.buttons["scores/chopin/nocturnes/op-15-no-1.mxl"].waitForNonExistence(within: 3))
        piece.tap()
        XCTAssertTrue(app.staticTexts["Downloaded “Nocturne, Op. 9 No. 2”. Tap it again to play"].waitForExistence(timeout: 5))
        sleep(1)
        try shot("official-downloaded")
        XCTAssertTrue(piece.label.contains("In your library"), piece.label)
        piece.tap()
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        // The keys work again after the text field
        if #available(iOS 17, *) {
            sleep(1)
            app.typeKey(" ", modifierFlags: [])
            XCTAssertEqual(app.buttons["play"].label, "Pause")
        }
        app.buttons["back"].tap()
        XCTAssertTrue(app.staticTexts["Frédéric Chopin"].waitForExistence(timeout: 3))
        try shot("official-folder")
        try delete("piece-5")
        app.buttons["back"].tap()
        try delete("folder-0")
    }

    func testHardwareKeyboard() throws {
        try needsKeys()
        app.launch()
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 5))
        app.typeKey(.downArrow, modifierFlags: [])
        app.typeKey("\n", modifierFlags: []) // .return would type Ctrl-M
        XCTAssertTrue(app.buttons["measure"].waitForExistence(timeout: 5))
        app.typeKey(.rightArrow, modifierFlags: [])
        app.typeKey(.rightArrow, modifierFlags: [])
        XCTAssertEqual(measure(), 3)
        app.typeKey(" ", modifierFlags: [])
        XCTAssertEqual(app.buttons["play"].label, "Pause")
        app.typeKey("1", modifierFlags: [])
        XCTAssertTrue(app.buttons["Right muted"].exists)
        // Nor does the system's player keep the keys after the app was left
        XCUIDevice.shared.press(.home)
        sleep(2)
        app.activate()
        sleep(1)
        app.typeKey("1", modifierFlags: [])
        XCTAssertFalse(app.buttons["Right muted"].exists)
        app.typeKey("q", modifierFlags: []) // XCTest does not deliver Escape; this does the same
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 5))
        app.typeKey("f", modifierFlags: [])
        XCTAssertTrue(app.buttons["Metronome"].waitForExistence(timeout: 5))
        app.typeKey(.tab, modifierFlags: [])
        XCTAssertTrue(app.buttons["Metronome"].isSelected)
        app.typeKey("q", modifierFlags: [])
        app.typeKey("e", modifierFlags: [])
        showClear()
        XCTAssertTrue(app.buttons["Clear"].isEnabled)
        try shot("free-keyboard")
    }
}

private extension XCUIElement {
    func waitForNonExistence(within seconds: Double) -> Bool {
        let e = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: self)
        return XCTWaiter.wait(for: [e], timeout: seconds) == .completed
    }
}
