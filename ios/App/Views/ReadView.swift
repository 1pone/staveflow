import SwiftUI

/// The score alone, for reading it at the piano. A narrow strip keeps what is needed at hand; the
/// rest of the controls are one tap away.
struct ReadView: View {
    @ObservedObject var model: AppModel
    @State private var showJump = false
    @State private var showMore = false
    @Environment(\.verticalSizeClass) private var height

    private var p: PlayInfo { model.play }

    var body: some View {
        GeometryReader { g in
            VStack(spacing: 0) {
                strip(width: g.size.width).padding(.horizontal, 14)
                Sheet(model: model).ignoresSafeArea(edges: .bottom)
            }
        }
        // As in PlayView
        .onChange(of: height) { _ in (showJump, showMore) = (false, false) }
    }

    private func strip(width: CGFloat) -> some View {
        let roomy = width >= 600
        // No room for every button at once
        let tight = width < 340 && !model.devices.isEmpty
        return HStack(spacing: roomy ? 10 : 2) {
            Button { model.togglePlay() } label: {
                Image(systemName: p.playing ? "pause.fill" : "play.fill")
                    .font(.system(size: 15))
                    .foregroundColor(.back)
                    .frame(width: 48, height: 28)
                    .background(Capsule().fill(Color.accent))
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(p.playing ? tr("Pause", "暂停") : tr("Play", "播放"))
            .accessibilityIdentifier("play")
            .padding(.trailing, roomy ? 0 : 6)
            if roomy { Text(p.title).fontWeight(.semibold).lineLimit(1).layoutPriority(-1) }
            Button { showJump = true } label: {
                Text(roomy ? tr("Measure \(p.measure + 1)/\(p.measures)", "小节 \(p.measure + 1)/\(p.measures)")
                    : "\(p.measure + 1)/\(p.measures)")
                    .monospacedDigit().foregroundColor(.faint).frame(minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain).fixedSize()
            .accessibilityIdentifier("measure")
            .popover(isPresented: $showJump) { Jump(model: model, measure: Double(p.measure), short: height == .compact) }
            if roomy, model.readPaged {
                Text(tr("Page \(model.read.page + 1)/\(model.read.pages)", "第 \(model.read.page + 1)/\(model.read.pages) 页"))
                    .monospacedDigit().foregroundColor(.faint).fixedSize()
                    .accessibilityIdentifier("page")
            }
            Spacer(minLength: 0)
            if !model.read.following {
                Button { model.followCursor() } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "location.fill").font(.system(size: 11))
                        if roomy { Text(tr("Back to the cursor", "回到游标")) }
                    }
                    .foregroundColor(.accent)
                    .padding(.horizontal, 10).frame(minHeight: 28)
                    .background(Capsule().fill(Color.accent.opacity(0.14)))
                    .overlay(Capsule().stroke(Color.accent.opacity(0.4)))
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain).fixedSize()
                .accessibilityLabel(tr("Back to the cursor", "回到游标"))
                .accessibilityIdentifier("follow")
            }
            if !model.devices.isEmpty {
                IconButton(symbol: "pianokeys", label: tr("Follow my playing", "跟谱"), on: model.listening, size: 16) {
                    model.toggleListening()
                }
                .accessibilityIdentifier("listen")
            }
            if !tight { paged }
            IconButton(symbol: "slider.horizontal.3", label: tr("More", "更多"), size: 16) { showMore = true }
                .popover(isPresented: $showMore) { more(tight: tight).smallSheet(short: height == .compact) }
            // Where the button that opened the full screen was
            IconButton(symbol: "arrow.down.right.and.arrow.up.left", label: tr("Leave full screen", "退出全屏"), size: 15) {
                model.closeReader()
            }
            .accessibilityIdentifier("unread")
        }
        .font(.system(size: 14))
        .frame(height: 44)
    }

    private var paged: some View {
        IconButton(symbol: model.readPaged ? "book" : "scroll", label: model.readPaged
            ? tr("Pages; change to scrolling", "翻页，点按改为滚动") : tr("Scrolling; change to pages", "滚动，点按改为翻页"), size: 16) {
            model.setPaged(!model.readPaged)
        }
        .accessibilityIdentifier("paged")
    }

    private func more(tight: Bool) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            Stepping(name: tr("Size", "谱面大小"), value: "\(Int((model.readSize * 100).rounded()))%", reset: { model.setZoom(1) }) {
                model.zoom($0)
            }
            Stepping(name: tr("Speed", "速度"), value: "\(p.speed)%", reset: { model.setSpeed(100) }) {
                model.setSpeed(p.speed + 5 * $0)
            }
            VolumeSlider(model: model)
            HStack(spacing: 12) {
                Button(tr("Back to start", "回到开头")) { model.toStart() }
                Spacer()
                if tight { paged }
                IconButton(symbol: "metronome", label: tr("Metronome", "节拍器"), on: p.metronome) { model.toggleMetronome() }
            }
        }
        .padding(24).frame(minWidth: 300)
        .foregroundColor(.text)
    }
}
