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
        app.buttons["Clear"].tap()
        XCTAssertFalse(app.buttons["Clear"].isEnabled)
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

    func testHardwareKeyboard() throws {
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
        app.typeKey("q", modifierFlags: []) // XCTest does not deliver Escape; this does the same
        XCTAssertTrue(app.buttons["piece-0"].waitForExistence(timeout: 5))
        app.typeKey("f", modifierFlags: [])
        XCTAssertTrue(app.buttons["Metronome"].waitForExistence(timeout: 5))
        app.typeKey(.tab, modifierFlags: [])
        XCTAssertTrue(app.buttons["Metronome"].isSelected)
        app.typeKey("q", modifierFlags: [])
        app.typeKey("e", modifierFlags: [])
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
