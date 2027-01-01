import SwiftUI

struct PlayView: View {
    @ObservedObject var model: AppModel
    @State private var showJump = false
    @State private var showMore = false
    @Environment(\.verticalSizeClass) private var height

    /// Height of everything below the piano.
    private static let panel: CGFloat = 88

    private var p: PlayInfo { model.play }

    var body: some View {
        GeometryReader { g in
            let wide = g.size.width >= 1000
            let roomy = g.size.width >= 600
            let tight = g.size.width < 440
            VStack(spacing: 0) {
                top(roomy: roomy, tight: tight).padding(.horizontal, 14)
                ZStack(alignment: .bottom) {
                    Stage(model: model, panel: Self.panel, folded: model.folded)
                    if model.folded {
                        floating.transition(.opacity).zIndex(1)
                    } else {
                        VStack(spacing: 0) {
                            HStack(spacing: 6) {
                                Progress(model: model, clock: model.clock)
                                fold(tr("Hide controls", "收起播放条"), "chevron.down", true, height: 32)
                            }
                            bottom(wide: wide, roomy: roomy, tight: tight).padding(.bottom, 4)
                        }
                        .padding(.leading, 14).padding(.trailing, 8)
                        .frame(height: Self.panel)
                        .background(Color.back)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                        .zIndex(1) // while it leaves it would otherwise be behind the stage
                    }
                }
                .clipped()
            }
        }
        // An open sheet would fill the screen after the turn, with no way to close it
        .onChange(of: height) { _ in (showJump, showMore) = (false, false) }
    }

    /// What is left of the controls when they are folded: over the waterfall, clear of the keys.
    private var floating: some View {
        GeometryReader { g in
            let piano = StageLayout(points: g.size, scale: 1, free: false, panel: Self.panel, folded: 1).piano
            HStack(spacing: 10) {
                fold(tr("Show controls", "展开播放条"), "chevron.up", false, height: 44)
                    .background(Circle().fill(Color.panel.opacity(0.92)))
                    .overlay(Circle().stroke(Color.line).allowsHitTesting(false))
                playButton(width: 56, height: 56)
                    .overlay(Capsule().stroke(Color.back, lineWidth: 2).allowsHitTesting(false))
            }
            .shadow(color: .black.opacity(0.5), radius: 6, y: 2)
            .padding(.trailing, 12).padding(.bottom, piano.height + 10)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
    }

    private func fold(_ label: String, _ symbol: String, _ on: Bool, height: CGFloat) -> some View {
        Button {
            withAnimation(.easeInOut(duration: StageView.foldSeconds)) { model.folded = on }
        } label: {
            Image(systemName: symbol).font(.system(size: 15, weight: .semibold))
                .foregroundColor(on ? .faint : .text)
                .frame(width: 44, height: height)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .hoverEffect()
        .accessibilityLabel(label)
        .accessibilityIdentifier("fold")
    }

    private func playButton(width: CGFloat, height: CGFloat) -> some View {
        Button { model.togglePlay() } label: {
            Image(systemName: p.playing ? "pause.fill" : "play.fill")
                .font(.system(size: 20))
                .foregroundColor(.back)
                .frame(width: width, height: height)
                .background(Capsule().fill(Color.accent))
                .frame(minHeight: 48)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(p.playing ? tr("Pause", "暂停") : tr("Play", "播放"))
        .accessibilityIdentifier("play")
    }

    private func top(roomy: Bool, tight: Bool) -> some View {
        HStack(spacing: roomy ? 14 : 8) {
            BackButton { model.close() }
            if roomy { Text(p.title).fontWeight(.semibold).lineLimit(1).layoutPriority(-1) }
            Button { showJump = true } label: {
                Text(roomy ? tr("Measure \(p.measure + 1)/\(p.measures)", "小节 \(p.measure + 1)/\(p.measures)")
                    : "\(p.measure + 1)/\(p.measures)")
                    .monospacedDigit().foregroundColor(.faint).frame(minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain).fixedSize()
            .accessibilityIdentifier("measure")
            .popover(isPresented: $showJump) { Jump(model: model, measure: Double(p.measure), short: height == .compact) }
            if roomy { Text("♩=\(p.bpm)").monospacedDigit().foregroundColor(.faint).fixedSize() }
            Spacer(minLength: 0)
            hand(tr("Left", "左手"), .leftHand, muted: p.muteLeft, icon: !tight) { model.toggleMute(left: true) }
            hand(tr("Right", "右手"), .accent, muted: p.muteRight, icon: !tight) { model.toggleMute(left: false) }
            IconButton(symbol: "arrow.up.left.and.arrow.down.right", label: tr("Read the score full screen", "全屏读谱"), size: 15) {
                model.openReader()
            }
            .accessibilityIdentifier("read")
        }
        .font(.system(size: 15))
    }

    private func hand(_ name: String, _ color: Color, muted: Bool, icon: Bool, _ f: @escaping () -> Void) -> some View {
        Button(action: f) {
            HStack(spacing: 5) {
                if icon {
                    Image(systemName: muted ? "speaker.slash.fill" : "speaker.wave.2.fill").font(.system(size: 11))
                }
                Text(name).strikethrough(muted)
            }
            .foregroundColor(muted ? .faint : color)
            .padding(.horizontal, 10).frame(minHeight: 34)
            .background(Capsule().fill(muted ? Color.clear : color.opacity(0.14)))
            .overlay(Capsule().stroke(muted ? Color.line : color.opacity(0.4)))
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).fixedSize()
        .accessibilityLabel(muted ? name + tr(" muted", "静音") : name)
    }

    private func bottom(wide: Bool, roomy: Bool, tight: Bool) -> some View {
        HStack(spacing: roomy ? 12 : 4) {
            HStack(spacing: roomy ? 4 : 0) {
                if roomy {
                    IconButton(symbol: "backward.end.fill", label: tr("Back to start", "回到开头")) { model.toStart() }
                }
                IconButton(symbol: "chevron.left.2", label: tr("Previous measure", "上一小节")) { model.step(-1) }
                playButton(width: 56, height: 40)
                IconButton(symbol: "chevron.right.2", label: tr("Next measure", "下一小节")) { model.step(1) }
            }
            if !tight { speed }
            Spacer(minLength: 0)
            loop(roomy: roomy)
            IconButton(symbol: "metronome", label: tr("Metronome", "节拍器"), on: p.metronome) { model.toggleMetronome() }
            if wide {
                zoom
                VolumeSlider(model: model).frame(width: 220)
            } else {
                IconButton(symbol: "slider.horizontal.3", label: tr("More", "更多")) { showMore = true }
                    .popover(isPresented: $showMore) {
                        VStack(alignment: .leading, spacing: 18) {
                            if tight { speed }
                            zoom
                            VolumeSlider(model: model)
                            if !roomy {
                                Button(tr("Back to start", "回到开头")) { model.toStart() }
                            }
                        }
                        .padding(24).frame(minWidth: 300)
                        .foregroundColor(.text)
                        .smallSheet(short: height == .compact)
                    }
            }
        }
        .frame(height: 52)
        // Without this the sheet of "More" would come back together with its button
        .onChange(of: wide) { _ in showMore = false }
    }

    private var speed: some View {
        Stepping(name: tr("Speed", "速度"), value: "\(p.speed)%", reset: { model.setSpeed(100) }) {
            model.setSpeed(p.speed + 5 * $0)
        }
    }

    /// Fewer seconds on screen means larger notes, so "+" makes the range longer.
    private var zoom: some View {
        Stepping(name: tr("Waterfall", "瀑布范围"), value: String(format: "%.1f s", p.window),
                 reset: { model.setWindow(3) }) {
            model.setWindow($0 > 0 ? p.window * 1.25 : p.window / 1.25)
        }
    }

    private func loop(roomy: Bool) -> some View {
        Button { model.toggleLoop() } label: {
            HStack(spacing: 5) {
                Image(systemName: "repeat").font(.system(size: 17, weight: .medium))
                if p.loop == 1 { Text(roomy ? tr("Set end", "定终点") : "A–") }
                if p.loop == 2, roomy { Text("\(mmss(p.loopStart))–\(mmss(p.loopEnd))").monospacedDigit() }
            }
            .font(.system(size: 14, weight: .medium))
            .foregroundColor(p.loop > 0 ? .accent : .text)
            .padding(.horizontal, 6)
            .frame(minWidth: 40, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).fixedSize()
        .hoverEffect()
        .accessibilityLabel([tr("Set loop start", "设循环起点"), tr("Set loop end", "设循环终点"),
                             tr("Clear loop", "取消循环")][p.loop])
        .accessibilityIdentifier("loop")
    }
}

extension View {
    /// For the content of a popover. `short` is a phone on its side.
    func smallSheet(short: Bool) -> some View { modifier(SmallSheet(short: short)) }
}

/// In narrow windows a popover becomes a sheet, which is kept low. On a phone on its side that
/// sheet would fill the screen with nothing outside to tap, so there it stays a popover.
private struct SmallSheet: ViewModifier {
    var short: Bool
    @Environment(\.dismiss) private var dismiss

    func body(content: Content) -> some View {
        if #available(iOS 16.4, *) {
            content.presentationDetents([.height(300)]).presentationCompactAdaptation(short ? .popover : .sheet)
        } else if short {
            // Older systems always fill the screen
            VStack(spacing: 0) {
                HStack {
                    Spacer()
                    Button(tr("Done", "完成")) { dismiss() }.font(.body.weight(.semibold)).frame(minHeight: 44)
                }
                .padding(.horizontal, 24)
                content.frame(maxHeight: .infinity)
            }
        } else if #available(iOS 16, *) {
            content.presentationDetents([.height(300)])
        } else {
            content
        }
    }
}

/// Go to any measure.
struct Jump: View {
    @ObservedObject var model: AppModel
    @State var measure: Double
    var short: Bool

    var body: some View {
        VStack(spacing: 14) {
            Text(tr("Go to measure \(Int(measure) + 1)", "跳到第 \(Int(measure) + 1) 小节"))
                .font(.headline.monospacedDigit())
            Slider(value: $measure, in: 0...Double(max(model.play.measures - 1, 1)), step: 1)
                .accessibilityLabel(tr("Measure", "小节"))
            HStack(spacing: 10) {
                ForEach([-8, -1, 1, 8], id: \.self) { d in
                    Button(d > 0 ? "+\(d)" : "−\(-d)") {
                        measure = min(max(measure + Double(d), 0), Double(max(model.play.measures - 1, 0)))
                    }
                    .buttonStyle(.bordered)
                    .monospacedDigit()
                }
            }
        }
        .padding(24).frame(minWidth: 320)
        .foregroundColor(.text)
        .smallSheet(short: short)
        .onChange(of: measure) { model.jump(toMeasure: Int($0)) }
    }
}

/// Time and progress; drag to move through the piece.
private struct Progress: View {
    @ObservedObject var model: AppModel
    @ObservedObject var clock: PlayClock
    @State private var dragging = false

    var body: some View {
        let p = model.play, end = max(p.end, 0.001)
        HStack(spacing: 12) {
            Text(mmss(clock.pos)).frame(minWidth: 36, alignment: .leading)
            GeometryReader { g in
                let w = g.size.width
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.line).frame(height: 4)
                    if p.loop > 0 {
                        let a = p.loopStart / end, b = p.loop == 2 ? p.loopEnd / end : a
                        Capsule().fill(Color(red: 90 / 255, green: 110 / 255, blue: 140 / 255))
                            .frame(width: max(w * (b - a), 4), height: 10).offset(x: w * a)
                    }
                    Capsule().fill(Color.accent).frame(width: w * min(clock.pos / end, 1), height: 4)
                    Circle().fill(Color.accent).frame(width: dragging ? 18 : 12, height: dragging ? 18 : 12)
                        .offset(x: w * min(clock.pos / end, 1) - (dragging ? 9 : 6))
                }
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0)
                    .onChanged { v in
                        if !dragging {
                            dragging = true
                            model.beginScrub()
                        }
                        model.scrub(to: Double(v.location.x / max(w, 1)) * p.end)
                    }
                    .onEnded { _ in
                        dragging = false
                        model.endScrub()
                    })
            }
            Text(mmss(p.end)).foregroundColor(.faint)
        }
        .font(.system(size: 13).monospacedDigit())
        .frame(height: 32)
        .accessibilityElement()
        .accessibilityLabel(tr("Position", "播放位置"))
        .accessibilityValue(mmss(clock.pos))
        .accessibilityIdentifier("progress")
        .accessibilityAdjustableAction { model.step($0 == .increment ? 1 : -1) }
    }
}
