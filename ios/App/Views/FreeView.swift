import SwiftUI

struct FreeView: View {
    @ObservedObject var model: AppModel
    @State private var showMore = false
    @Environment(\.verticalSizeClass) private var height

    private var f: FreeInfo { model.free }

    var body: some View {
        GeometryReader { g in
            let wide = g.size.width >= 900
            let roomy = g.size.width >= 600
            VStack(spacing: 0) {
                HStack(spacing: 14) {
                    BackButton { model.close() }
                    if roomy { Text(tr("Free play", "自由演奏")).fontWeight(.semibold).fixedSize() }
                    Spacer(minLength: 0)
                    HStack(spacing: 6) {
                        Image(systemName: "pianokeys")
                        Text(model.devices.isEmpty ? tr("No MIDI keyboard", "未连接 MIDI 键盘")
                            : model.devices.joined(separator: tr(", ", "、")))
                            .lineLimit(1)
                    }
                    .font(.footnote)
                    .foregroundColor(model.devices.isEmpty ? .faint : .good)
                }
                .font(.system(size: 15))
                .padding(.horizontal, 14)
                Stage(model: model)
                HStack(spacing: roomy ? 12 : 4) {
                    Stepping(name: tr("Octave", "八度"), value: "C\(f.base / 12 - 1)", width: 40) { model.octave($0) }
                    Button { model.toggleSustain() } label: {
                        Text(tr("Sustain", "延音"))
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(f.sustain ? .back : .text)
                            .padding(.horizontal, 14).frame(minHeight: 44)
                            .background(RoundedRectangle(cornerRadius: 10).fill(f.sustain ? Color.accent : Color.panel))
                    }
                    .buttonStyle(.plain).fixedSize()
                    .accessibilityAddTraits(f.sustain ? .isSelected : [])
                    Spacer(minLength: 0)
                    IconButton(symbol: "metronome", label: tr("Metronome", "节拍器"), on: f.metronome) {
                        model.toggleFreeMetronome()
                    }
                    if roomy { tempo }
                    if roomy { clear }
                    if wide { VolumeSlider(model: model).frame(width: 220) } else {
                        IconButton(symbol: "slider.horizontal.3", label: tr("More", "更多")) { showMore = true }
                            .popover(isPresented: $showMore) {
                                VStack(alignment: .leading, spacing: 18) {
                                    if !roomy { HStack { tempo; Spacer(); clear } }
                                    VolumeSlider(model: model)
                                }
                                .padding(24).frame(minWidth: 300)
                                .foregroundColor(.text)
                                .smallSheet(short: height == .compact)
                            }
                    }
                }
                .frame(height: 56)
                .padding(.horizontal, 14).padding(.bottom, 4)
            }
            .onChange(of: wide) { _ in showMore = false }
        }
        .onChange(of: height) { _ in showMore = false } // as in PlayView
    }

    private var tempo: some View {
        Stepping(name: tr("Tempo", "拍速"), value: "♩=\(f.bpm)", width: 58, reset: { model.setTempo(90) }) {
            model.setTempo(f.bpm + 5 * $0)
        }
    }

    private var clear: some View {
        IconButton(symbol: "eraser", label: tr("Clear", "清空")) { model.clearNotes() }
            .disabled(!f.hasNotes)
            .opacity(f.hasNotes ? 1 : 0.4)
    }
}
