import SwiftUI

extension Color {
    static let back = Color(red: 16 / 255, green: 18 / 255, blue: 24 / 255)
    static let panel = Color(red: 26 / 255, green: 30 / 255, blue: 40 / 255)
    static let line = Color(red: 52 / 255, green: 58 / 255, blue: 72 / 255)
    static let text = Color(red: 222 / 255, green: 226 / 255, blue: 234 / 255)
    static let faint = Color(red: 142 / 255, green: 150 / 255, blue: 166 / 255)
    static let accent = Color(red: 86 / 255, green: 196 / 255, blue: 1)
    static let leftHand = Color(red: 1, green: 170 / 255, blue: 76 / 255)
    static let good = Color(red: 140 / 255, green: 226 / 255, blue: 130 / 255)
    static let bad = Color(red: 1, green: 130 / 255, blue: 120 / 255)
}

struct RootView: View {
    @ObservedObject var model: AppModel

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Color.back.ignoresSafeArea()
            Group {
                switch model.screen {
                case .library: LibraryView(model: model)
                case .play: Group { if model.reading { ReadView(model: model) } else { PlayView(model: model) } }.id(model.opened)
                case .free: FreeView(model: model)
                }
            }
            if let t = model.toast {
                Text(t.text)
                    .font(.subheadline)
                    .foregroundColor(t.bad ? .bad : .good)
                    .padding(.horizontal, 14).padding(.vertical, 9)
                    .background(RoundedRectangle(cornerRadius: 10).fill(Color.panel))
                    .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.line))
                    .padding(12)
                    .padding(.bottom, 64)
                    .allowsHitTesting(false)
                    .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.2), value: model.toast?.text)
        .foregroundColor(.text)
        .tint(.accent)
        .persistentSystemOverlaysHidden()
        .sheet(isPresented: $model.choosingSound) { SoundsView(model: model) }
        .sheet(isPresented: $model.browsing, onDismiss: { model.leftOfficial() }) { OfficialView(model: model) }
        .sheet(item: $model.editing, onDismiss: { model.takeKeys() }) { EditView(model: model, row: $0) }
        .confirmDelete($model.confirmDelete, model) { model.delete($0) }
    }
}

extension View {
    func confirmDelete(_ row: Binding<Row?>, _ model: AppModel, _ delete: @escaping (Row) -> Void) -> some View {
        alert(tr("Delete", "删除"), isPresented: Binding(
            get: { row.wrappedValue != nil }, set: { if !$0 { row.wrappedValue = nil } }),
            presenting: row.wrappedValue) { r in
            Button(tr("Delete", "删除"), role: .destructive) { delete(r) }
            Button(tr("Cancel", "取消"), role: .cancel) {}
        } message: { r in Text(model.deleting(r)) }
    }
}

private extension View {
    /// Dims the home indicator, which sits below the controls.
    @ViewBuilder func persistentSystemOverlaysHidden() -> some View {
        if #available(iOS 16, *) { persistentSystemOverlays(.hidden) } else { self }
    }
}

// MARK: Shared controls

/// A square symbol button, at least 44 points for the finger.
struct IconButton: View {
    var symbol: String
    var label: String
    var on = false
    var size: CGFloat = 18
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: size, weight: .medium))
                .foregroundColor(on ? .accent : .text)
                .frame(minWidth: 40, minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .hoverEffect()
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// − value +, with an optional action for the value.
struct Stepping: View {
    var name: String
    var value: String
    var width: CGFloat = 52
    var reset: (() -> Void)?
    var change: (Int) -> Void

    var body: some View {
        HStack(spacing: 0) {
            IconButton(symbol: "minus", label: tr("Less: ", "减小") + name, size: 14) { change(-1) }
            Button { reset?() } label: {
                VStack(spacing: 1) {
                    Text(value).font(.system(size: 15, weight: .medium).monospacedDigit())
                    Text(name).font(.system(size: 10)).foregroundColor(.faint)
                }
                .frame(minWidth: width, minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .allowsHitTesting(reset != nil)
            IconButton(symbol: "plus", label: tr("More: ", "增大") + name, size: 14) { change(1) }
        }
        .lineLimit(1)
        .fixedSize()
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.panel))
    }
}

struct VolumeSlider: View {
    @ObservedObject var model: AppModel

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: model.volume == 0 ? "speaker.slash.fill" : "speaker.wave.2.fill")
                .font(.system(size: 13)).foregroundColor(.faint).frame(width: 20)
            Slider(value: Binding(get: { Double(model.volume) }, set: { model.setVolume(Int($0)) }), in: 0...150)
                .accessibilityLabel(tr("Volume", "音量"))
            Text("\(model.volume)%").font(.system(size: 13).monospacedDigit())
                .foregroundColor(.faint).frame(width: 42, alignment: .trailing)
        }
    }
}

struct BackButton: View {
    var action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: "chevron.left").font(.system(size: 17, weight: .semibold))
                Text(tr("Library", "曲库"))
            }
            .foregroundColor(.accent)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .fixedSize()
        .accessibilityIdentifier("back")
    }
}
