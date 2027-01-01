import QuartzCore
import StaveflowCore
import SwiftUI
import UIKit

/// A Metal layer that draws frames as long as something moves.
class FrameView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }

    let model: AppModel
    let renderer: Renderer
    private(set) var link: CADisplayLink?
    let stats = FrameStats()

    init(model: AppModel, renderer: Renderer) {
        self.model = model
        self.renderer = renderer
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        isOpaque = true
        let l = layer as! CAMetalLayer
        l.device = renderer.device
        l.pixelFormat = .bgra8Unorm
        // The palette is sRGB; without this wide-gamut screens would oversaturate it
        l.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        l.framebufferOnly = true
    }

    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        link?.invalidate()
        link = nil
        guard let window else {
            // The next view may already be there
            if model.stage === self { (model.stage, model.wakeStage) = (nil, nil) }
            return
        }
        contentScaleFactor = window.screen.scale
        let l = CADisplayLink(target: Weak(self), selector: #selector(Weak.frame))
        let fps = Float(window.screen.maximumFramesPerSecond)
        l.preferredFrameRateRange = CAFrameRateRange(minimum: min(60, fps), maximum: fps, preferred: fps)
        l.add(to: .main, forMode: .common)
        link = l
        model.stage = self
        model.wakeStage = { [weak self] in self?.link?.isPaused = false }
        setNeedsLayout()
    }

    /// CADisplayLink retains its target.
    private final class Weak: NSObject {
        weak var view: FrameView?
        init(_ v: FrameView) { view = v }
        @objc func frame(_ l: CADisplayLink) {
            // Apps may not draw there
            if view?.model.inBackground == true { l.isPaused = true } else { view?.frame(l) }
        }
    }

    func frame(_ l: CADisplayLink) {}

    /// `make` prepares the frame and returns what encodes it.
    func present(_ l: CADisplayLink, since t0: Double,
                 _ make: () -> (MTLTexture, @escaping (MTLCommandBuffer) -> Void) -> Void) {
        let encode = make()
        let t1 = CACurrentMediaTime()
        // Waiting for a free drawable is not work, so it is left out of the CPU time
        guard let d = (layer as! CAMetalLayer).nextDrawable() else {
            l.isPaused = false
            return
        }
        let t2 = CACurrentMediaTime()
        encode(d.texture) { $0.present(d) }
        stats.add(cpu: CACurrentMediaTime() - t2 + t1 - t0, gpu: renderer.gpuSeconds, at: l.timestamp)
    }
}

/// Staff, waterfall and piano, with all their gestures.
final class StageView: FrameView {
    private var layout = StageLayout(points: .zero, scale: 2, free: false)
    private var keyboard = KeyboardView(first: 0, count: 52)
    private var geometry: SFGeometry?
    private var lastState = SFPlayState()
    private var touches: [ObjectIdentifier: Finger] = [:]
    private var pinch: (distance: CGFloat, window: Double)?
    private var scrubbing = false
    /// Height of the controls over the bottom edge, and whether they are folded away.
    private let panel: CGFloat
    private var folded: Bool
    private var foldStart: Double?
    static let foldSeconds = 0.28

    private struct Finger {
        enum Area { case staff, fall, piano }
        var area: Area
        var start: CGPoint
        var at: CGPoint
        var key: UInt8?
        var moved = false
        /// Position when a drag began: staff spaces or seconds
        var origin = 0.0
    }

    init(model: AppModel, renderer: Renderer, panel: CGFloat = 0, folded: Bool = false) {
        self.panel = panel
        self.folded = folded
        super.init(model: model, renderer: renderer)
        accessibilityIdentifier = "stage"
        renderer.header = { [model] m in
            var n = 0, w: Float = 0
            let p = sf_header(model.app, m, &n, &w)
            return (Array(UnsafeBufferPointer(start: p, count: n)), w)
        }
        var g = SFGeometry()
        geometry = sf_geometry(model.app, &g) ? g : nil
        renderer.load(geometry)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let window, bounds.width > 0, bounds.height > 0 else { return }
        arrange(folded: folded ? 1 : 0)
        (layer as! CAMetalLayer).drawableSize = layout.size
        link?.isPaused = false
    }

    private func arrange(folded: CGFloat) {
        layout = StageLayout(points: bounds.size, scale: window?.screen.scale ?? layout.scale,
                             free: geometry == nil, panel: panel, folded: folded)
    }

    /// Makes room for the staff, or gives it back, while the controls slide.
    func setFolded(_ on: Bool) {
        guard on != folded else { return }
        folded = on
        foldStart = CACurrentMediaTime()
        link?.isPaused = false
    }

    private func animateFold(_ now: Double) {
        guard let start = foldStart else { return }
        let t = min(max((now - start) / Self.foldSeconds, 0), 1)
        let eased = CGFloat(t * t * (3 - 2 * t))
        arrange(folded: folded ? eased : 1 - eased)
        if t == 1 { foldStart = nil }
    }

    override func frame(_ l: CADisplayLink) {
        let t0 = CACurrentMediaTime()
        // Keep going for what is under the fingers as well
        if !model.advance(to: l.targetTimestamp) && touches.isEmpty && foldStart == nil { l.isPaused = true }
        animateFold(l.targetTimestamp)
        guard layout.size.width > 0 else { return }
        present(l, since: t0) {
            let f = makeFrame(host: l.targetTimestamp)
            return { [renderer] in _ = renderer.render(f, to: $0, present: $1) }
        }
    }

    private func makeFrame(host: Double) -> StageFrame {
        var f = StageFrame(layout: layout, keyboard: keyboard)
        sf_keys(model.app, &f.keys)
        var s = SFPlayState(), g = SFLiveGeometry()
        if let geometry, sf_play_state(model.app, &s) {
            lastState = s
            f.play = s
            keyboard = .fit(width: bounds.width, minKey: 11, low: geometry.low_key, high: geometry.high_key)
        } else {
            // How long a note takes to cross the staff, at eight spaces a second
            let spaces = layout.staff.width / max(layout.staff.height / 21, 1)
            if sf_live_geometry(model.app, host, Double(spaces / 8) + 1, 4, &g) { f.live = g }
            keyboard = .hand(width: bounds.width, base: UInt8(model.free.base))
            if model.hasKeyboard { f.typingBase = model.free.base }
        }
        f.keyboard = keyboard
        return f
    }

    // MARK: Touch

    private func area(_ p: CGPoint) -> Finger.Area {
        let y = p.y * layout.scale
        return y < layout.staff.maxY ? .staff : y < layout.fall.maxY ? .fall : .piano
    }

    /// The key under a finger, and how hard it was hit: harder towards the front edge.
    private func key(_ p: CGPoint) -> (UInt8, UInt8)? {
        let unit = bounds.width / CGFloat(keyboard.count * 6)
        let x = Float(p.x / unit) + Float(keyboard.first * 6)
        let y = (p.y * layout.scale - layout.piano.minY) / layout.piano.height
        let depth = min(max(y, 0), 1)
        if y < 0.6, let b = Keys.blacks.first(where: { x >= $0.x - 0.3 && x < $0.x + $0.width + 0.3 }) {
            return (b.midi, UInt8(70 + 40 * depth / 0.6))
        }
        return Keys.whites.first { x >= $0.x && x < $0.x + $0.width }.map { ($0.midi, UInt8(60 + 50 * depth)) }
    }

    override func touchesBegan(_ new: Set<UITouch>, with event: UIEvent?) {
        for t in new {
            let p = t.location(in: self)
            var f = Finger(area: area(p), start: p, at: p)
            if f.area == .piano, let (k, v) = key(p) {
                f.key = k
                model.press(k, velocity: v)
            }
            touches[ObjectIdentifier(t)] = f
        }
        let fingers = touches.values.filter { $0.area != .piano }
        if fingers.count == 2, geometry != nil {
            stopScrub()
            pinch = (Self.distance(fingers[0], fingers[1]), lastState.window)
        }
    }

    override func touchesMoved(_ moved: Set<UITouch>, with event: UIEvent?) {
        for t in moved {
            let id = ObjectIdentifier(t)
            guard var f = touches[id] else { continue }
            f.at = t.location(in: self)
            let d = CGPoint(x: f.at.x - f.start.x, y: f.at.y - f.start.y)
            switch f.area {
            case .piano:
                // Sliding along the keys plays them one after another
                let now = key(f.at)
                if now?.0 != f.key {
                    if let k = f.key { model.release(k) }
                    if let (k, v) = now { model.press(k, velocity: v) }
                    f.key = now?.0
                }
            case .staff, .fall:
                guard geometry != nil, pinch == nil else { break }
                if !f.moved, abs(f.area == .staff ? d.x : d.y) > 8, !scrubbing {
                    f.moved = true
                    scrubbing = true
                    model.beginScrub()
                    f.start = f.at
                    f.origin = f.area == .staff ? Double(lastState.scroll_x) : lastState.pos
                } else if f.moved, f.area == .staff {
                    model.scrub(toX: Float(f.origin - Double(d.x * layout.scale / renderer.staffSpace)))
                } else if f.moved {
                    model.scrub(to: f.origin + Double(d.y * layout.scale / layout.fall.height) * lastState.window)
                } else if abs(d.x) > 12 || abs(d.y) > 12 {
                    f.start.x = -1e6 // too far for a tap
                }
            }
            touches[id] = f
        }
        let fingers = touches.values.filter { $0.area != .piano }
        if let pinch, fingers.count == 2 {
            model.setWindow(pinch.window * Double(pinch.distance / Self.distance(fingers[0], fingers[1])))
        }
    }

    override func touchesEnded(_ ended: Set<UITouch>, with event: UIEvent?) { lift(ended, tap: true) }
    override func touchesCancelled(_ ended: Set<UITouch>, with event: UIEvent?) { lift(ended, tap: false) }

    private func lift(_ ended: Set<UITouch>, tap: Bool) {
        for t in ended {
            guard let f = touches.removeValue(forKey: ObjectIdentifier(t)) else { continue }
            if let k = f.key { model.release(k) }
            if f.moved { stopScrub() }
            let near = hypot(f.at.x - f.start.x, f.at.y - f.start.y) < 12
            if tap, near, !f.moved, pinch == nil, f.area != .piano, geometry != nil { model.togglePlay() }
        }
        if !touches.values.contains(where: { $0.area != .piano }) { pinch = nil }
    }

    private static func distance(_ a: Finger, _ b: Finger) -> CGFloat {
        max(hypot(a.at.x - b.at.x, a.at.y - b.at.y), 40)
    }

    private func stopScrub() {
        if scrubbing {
            scrubbing = false
            model.endScrub()
        }
    }
}

/// CPU and GPU time per frame, printed once a second when started with `-perf`.
final class FrameStats {
    static let enabled = ProcessInfo.processInfo.arguments.contains("-perf")
    private var cpu: [Double] = [], gpu: [Double] = [], begin = 0.0, last = 0.0, longest = 0.0

    func add(cpu c: Double, gpu g: Double, at t: Double) {
        guard Self.enabled else { return }
        if t - last > 0.25 { (begin, longest) = (t, 0); cpu = []; gpu = [] } else { longest = max(longest, t - last) }
        last = t
        cpu.append(c)
        gpu.append(g)
        guard t - begin >= 1 else { return }
        let n = Double(cpu.count)
        let s = cpu.sorted()
        NSLog("PERF fps %.1f, longest gap %.1f ms, cpu avg %.3f p99 %.3f ms, gpu avg %.3f ms",
              (n - 1) / (t - begin), longest * 1000, cpu.reduce(0, +) / n * 1000,
              s[Int(n * 0.99)] * 1000, gpu.reduce(0, +) / n * 1000)
        begin = t
        longest = 0
        cpu = [c]
        gpu = [g]
    }
}

struct Stage: UIViewRepresentable {
    let model: AppModel
    var panel: CGFloat = 0
    var folded = false
    static let renderer = MTLCreateSystemDefaultDevice().flatMap(Renderer.init)

    func makeUIView(context: Context) -> UIView {
        guard let r = Self.renderer else {
            let l = UILabel()
            l.text = tr("Metal is not available", "无法使用 Metal")
            l.textColor = .white
            l.textAlignment = .center
            return l
        }
        return StageView(model: model, renderer: r, panel: panel, folded: folded)
    }
    func updateUIView(_ v: UIView, context: Context) { (v as? StageView)?.setFolded(folded) }
}
