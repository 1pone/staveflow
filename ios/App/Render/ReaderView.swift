import QuartzCore
import StaveflowCore
import SwiftUI
import UIKit

/// The full screen score. Where it is and when it moves is up to the engine (src/reader.rs).
final class ReaderView: FrameView {
    private var scale: CGFloat { window?.screen.scale ?? 2 }
    private var size = CGSize.zero
    private var space: CGFloat = 1
    /// What the lines were laid out for.
    private var laid: (CGSize, Double)?
    private var touches: [ObjectIdentifier: Finger] = [:]
    private var pinch: (distance: CGFloat, zoom: Double)?

    private struct Finger {
        var start: CGPoint
        var at: CGPoint
        var time: Double
        /// Points per second, downwards.
        var speed: CGFloat = 0
        var moved = false
    }

    override init(model: AppModel, renderer: Renderer) {
        super.init(model: model, renderer: renderer)
        accessibilityIdentifier = "reader"
        var g = SFGeometry()
        renderer.load(sf_geometry(model.app, &g) ? g : nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard window != nil, bounds.width > 0, bounds.height > 0 else { return }
        size = CGSize(width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded())
        (layer as! CAMetalLayer).drawableSize = size
        arrange()
    }

    /// Breaks the lines again if the size of the view or of the music has changed.
    func arrange() {
        guard size.width > 0, laid.map({ $0 != (size, model.readZoom) }) ?? true else { return }
        laid = (size, model.readZoom)
        space = model.layoutReading(size, scale: scale)
        var s = SFSheet()
        if sf_sheet(model.app, &s) { renderer.load(sheet: s) }
        link?.isPaused = false
    }

    override func frame(_ l: CADisplayLink) {
        let t0 = CACurrentMediaTime()
        if !model.advance(to: l.targetTimestamp) && touches.isEmpty { l.isPaused = true }
        var s = SFPlayState(), r = SFReading()
        guard size.width > 0, sf_play_state(model.app, &s), sf_reading(model.app, &r) else { return }
        present(l, since: t0) {
            let f = ReadFrame(size: size, space: space, reading: r, tick: s.tick)
            return { [renderer] in _ = renderer.render(f, to: $0, present: $1) }
        }
    }

    // MARK: Touch

    /// Width of the strips at both sides that turn the page.
    private var edge: CGFloat { max(bounds.width * 0.08, 40) }

    override func touchesBegan(_ new: Set<UITouch>, with event: UIEvent?) {
        for t in new {
            let p = t.location(in: self)
            touches[ObjectIdentifier(t)] = Finger(start: p, at: p, time: t.timestamp)
        }
        if touches.count == 2 {
            pinch = (distance, model.readSize)
        }
    }

    override func touchesMoved(_ moved: Set<UITouch>, with event: UIEvent?) {
        for t in moved {
            let id = ObjectIdentifier(t)
            guard var f = touches[id] else { continue }
            let p = t.location(in: self)
            let dy = p.y - f.at.y, dt = max(t.timestamp - f.time, 0.001)
            if !f.moved, hypot(p.x - f.start.x, p.y - f.start.y) > 10 { f.moved = true }
            if f.moved, pinch == nil {
                sf_read_drag(model.app, Float(dy * scale / space))
                model.changed()
            }
            f.speed += (dy / dt - f.speed) * 0.4
            (f.at, f.time) = (p, t.timestamp)
            touches[id] = f
        }
        if let pinch, touches.count == 2 {
            model.setZoom(pinch.zoom * Double(distance / pinch.distance))
        }
    }

    override func touchesEnded(_ ended: Set<UITouch>, with event: UIEvent?) { lift(ended, tap: true) }
    override func touchesCancelled(_ ended: Set<UITouch>, with event: UIEvent?) { lift(ended, tap: false) }

    private func lift(_ ended: Set<UITouch>, tap: Bool) {
        for t in ended {
            guard let f = touches.removeValue(forKey: ObjectIdentifier(t)), pinch == nil else { continue }
            let d = CGPoint(x: f.at.x - f.start.x, y: f.at.y - f.start.y)
            if f.moved {
                if !model.readPaged {
                    // A finger that rested before it left does not throw the music
                    let speed = t.timestamp - f.time < 0.1 ? f.speed : 0
                    sf_read_release(model.app, Float(speed * scale / space))
                    model.changed()
                } else if tap, abs(d.x) > 40, abs(d.x) > abs(d.y) {
                    model.turn(d.x < 0 ? 1 : -1)
                }
            } else if tap {
                if model.readPaged, f.at.x < edge { model.turn(-1) }
                else if model.readPaged, f.at.x > bounds.width - edge { model.turn(1) }
                else { model.tapSheet(CGPoint(x: f.at.x * scale / space, y: f.at.y * scale / space)) }
            }
        }
        if touches.isEmpty { pinch = nil }
    }

    private var distance: CGFloat {
        let f = Array(touches.values)
        return max(hypot(f[0].at.x - f[1].at.x, f[0].at.y - f[1].at.y), 40)
    }
}

struct Sheet: UIViewRepresentable {
    @ObservedObject var model: AppModel

    func makeUIView(context: Context) -> UIView {
        Stage.renderer.map { ReaderView(model: model, renderer: $0) } ?? UIView()
    }
    func updateUIView(_ v: UIView, context: Context) { (v as? ReaderView)?.arrange() }
}
