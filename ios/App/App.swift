import GameController
import SwiftUI
import UIKit
import UniformTypeIdentifiers

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ app: UIApplication,
                     didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        // The list of the library shows what is behind it; from iOS 16 on SwiftUI can say so itself
        if #unavailable(iOS 16) { UITableView.appearance().backgroundColor = .clear }
        return true
    }

    func application(_ app: UIApplication, configurationForConnecting session: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let c = UISceneConfiguration(name: nil, sessionRole: session.role)
        c.delegateClass = SceneDelegate.self
        return c
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    /// One engine for the process, even if the system rebuilds the scene.
    static let model = Result { try AppModel() }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let w = UIWindow(windowScene: scene)
        w.overrideUserInterfaceStyle = .dark
        w.backgroundColor = UIColor(Color.back)
        switch Self.model {
        case .success(let m):
            LaunchOptions.apply(to: m)
            w.rootViewController = RootController(model: m)
            open(options.urlContexts)
        case .failure(let e):
            let why = (e as? AppModel.EngineError)?.message ?? e.localizedDescription
            w.rootViewController = UIHostingController(rootView: Text(why).padding())
        }
        window = w
        w.makeKeyAndVisible()
    }

    private func open(_ urls: Set<UIOpenURLContext>) {
        guard case .success(let m) = Self.model else { return }
        // Several files: import all, play none
        if urls.count == 1 { m.openFile(urls.first!.url) } else { urls.forEach { m.importFile($0.url) } }
    }

    func scene(_ scene: UIScene, openURLContexts urls: Set<UIOpenURLContext>) { open(urls) }
    func sceneWillEnterForeground(_ scene: UIScene) { try? Self.model.get().enterForeground() }
    func sceneDidEnterBackground(_ scene: UIScene) { try? Self.model.get().enterBackground() }
    func sceneDidBecomeActive(_ scene: UIScene) { try? Self.model.get().activate() }
    func sceneWillResignActive(_ scene: UIScene) { try? Self.model.get().resign() }
}

/// For screenshots and measurements: -open <n>, -free, -seek <s>, -play, -perf, -sounds, -official, -lang en|zh, -folded yes|no,
/// -read page|scroll, -zoom <n>.
enum LaunchOptions {
    static func apply(to m: AppModel) {
        let a = ProcessInfo.processInfo.arguments
        func value(_ k: String) -> String? { a.firstIndex(of: k).flatMap { a.indices.contains($0 + 1) ? a[$0 + 1] : nil } }
        if let l = value("-lang"), (l == "zh") != Lang.zh { m.toggleLanguage() }
        if let f = value("-folded") { m.folded = f == "yes" }
        if a.contains("-free") { m.openFree() }
        if a.contains("-sounds") { m.choosingSound = true }
        if a.contains("-official") { m.openOfficial() }
        guard let i = value("-open").flatMap(Int.init) else { return }
        m.open(i)
        if let s = value("-seek").flatMap(Double.init) { m.scrub(to: s) }
        if let r = value("-read") {
            m.setPaged(r == "page")
            m.setZoom(value("-zoom").flatMap(Double.init) ?? 1)
            m.openReader()
        }
        if a.contains("-play") { DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { m.setPlaying(true) } }
    }
}

/// Hosts the interface and receives the hardware keyboard and the file picker.
final class RootController: UIHostingController<RootView>, UIDocumentPickerDelegate {
    private let model: AppModel

    init(model: AppModel) {
        self.model = model
        super.init(rootView: RootView(model: model))
        model.pickFiles = { [weak self] in self?.pick() }
        model.takeKeys = { [weak self] in self?.becomeFirstResponder() }
        let c = NotificationCenter.default
        for n in [Notification.Name.GCKeyboardDidConnect, .GCKeyboardDidDisconnect] {
            c.addObserver(self, selector: #selector(keyboardChanged), name: n, object: nil)
        }
        keyboardChanged()
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func keyboardChanged() {
        DispatchQueue.main.async { [model] in
            model.hasKeyboard = GCKeyboard.coalesced != nil
            model.changed()
        }
    }

    // Fingers on the lowest keys must not start the home gesture
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { .bottom }
    override var prefersStatusBarHidden: Bool { true }
    override var canBecomeFirstResponder: Bool { true }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        becomeFirstResponder()
    }

    // MARK: File picker

    private func pick() {
        // The sheet for the sounds may be open, but nothing on top of it
        guard let top = model.choosingSound ? presentedViewController : self, top.presentedViewController == nil
        else { return }
        let names = ["mid", "midi", "musicxml", "xml", "mxl", "sf2"]
        let types = Set(names.compactMap { UTType(filenameExtension: $0) } + [.midi, .xml])
        let p = UIDocumentPickerViewController(forOpeningContentTypes: Array(types), asCopy: true)
        p.allowsMultipleSelection = true
        p.delegate = self
        top.present(p, animated: true)
    }

    func documentPicker(_ c: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        urls.forEach { model.importFile($0) }
        becomeFirstResponder()
    }

    // MARK: Hardware keyboard

    /// Keys the system would otherwise use to move the focus; these repeat while held.
    private static let special: [(String, AppModel.Key)] = [
        (UIKeyCommand.inputUpArrow, .up), (UIKeyCommand.inputDownArrow, .down),
        (UIKeyCommand.inputLeftArrow, .left), (UIKeyCommand.inputRightArrow, .right),
        (UIKeyCommand.inputPageUp, .pageUp), (UIKeyCommand.inputPageDown, .pageDown),
        (UIKeyCommand.inputHome, .home), (UIKeyCommand.inputEnd, .end),
        (UIKeyCommand.inputEscape, .escape), ("\t", .tab),
    ]

    private static let whileSearching: [AppModel.Key] = [.up, .down, .pageUp, .pageDown, .escape]

    override var keyCommands: [UIKeyCommand]? {
        guard presentedViewController == nil, !model.composing() else { return nil }
        // Left and right belong to the text while there is a cursor
        return Self.special.filter { !model.searching || Self.whileSearching.contains($0.1) }.map { input, _ in
            let c = UIKeyCommand(input: input, modifierFlags: [], action: #selector(command))
            c.wantsPriorityOverSystemBehavior = true
            return c
        }
    }

    @objc private func command(_ c: UIKeyCommand) {
        if let k = Self.special.first(where: { $0.0 == c.input })?.1 { _ = model.keyDown(k, code: -1) }
    }

    /// Physical keys rather than characters, so that the input method does not matter. Those in
    /// `special` arrive as commands, and are left out here so that they do not count twice.
    static func key(_ code: UIKeyboardHIDUsage, shift: Bool = false) -> AppModel.Key? {
        let c = code.rawValue
        switch c {
        case 0x04...0x1D: return .char(Character(UnicodeScalar(UInt8(0x61 + c - 0x04)))) // a-z
        case 0x1E...0x26: return .char(Character(UnicodeScalar(UInt8(0x31 + c - 0x1E)))) // 1-9
        case 0x27: return .char("0")
        case 0x28, 0x58: return .enter
        case 0x2A, 0x4C: return .backspace
        case 0x2C: return .space
        case 0x2D: return .char("-")
        case 0x2E: return .char("=")
        case 0x2F: return .char("[")
        case 0x30: return .char("]")
        case 0x33: return .char(";")
        case 0x36: return .char(shift ? "<" : ",")
        case 0x37: return .char(shift ? ">" : ".")
        case 0x38: return .char("/")
        default: return nil
        }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var rest = presses
        for p in presses {
            guard let k = p.key, k.modifierFlags.isDisjoint(with: [.command, .control, .alternate]),
                  presentedViewController == nil, !model.searching, let key = Self.key(k.keyCode, shift: k.modifierFlags.contains(.shift)),
                  model.keyDown(key, code: k.keyCode.rawValue)
            else { continue }
            rest.remove(p)
        }
        if !rest.isEmpty { super.pressesBegan(rest, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        for p in presses { if let k = p.key { model.keyUp(code: k.keyCode.rawValue) } }
        super.pressesEnded(presses, with: event)
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        for p in presses { if let k = p.key { model.keyUp(code: k.keyCode.rawValue) } }
        super.pressesCancelled(presses, with: event)
    }
}
