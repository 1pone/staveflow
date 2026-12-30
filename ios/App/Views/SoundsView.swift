import SwiftUI

/// Chooses the piano sound: downloads, imports and deletes.
struct SoundsView: View {
    @ObservedObject var model: AppModel
    @State private var confirmDelete: Sound?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(tr("Piano sound", "钢琴音色")).font(.headline)
                Spacer()
                Button(tr("Done", "完成")) { model.choosingSound = false }
                    .font(.body.weight(.semibold)).foregroundColor(.accent).frame(minHeight: 44)
                    .accessibilityIdentifier("sounds-done")
            }
            .padding(.horizontal, 20).padding(.top, 10)
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(model.sounds, content: row)
                    Button { model.pickFiles() } label: {
                        Label(tr("Import an .sf2 soundfont", "导入 .sf2 音色库"), systemImage: "square.and.arrow.down")
                            .foregroundColor(.accent)
                            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
                            .padding(.horizontal, 12).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(model.soundJob != nil)
                }
                .padding(.horizontal, 8).padding(.vertical, 6)
            }
            // Messages on the library are behind this sheet
            if let t = model.toast {
                Text(t.text).font(.subheadline).foregroundColor(t.bad ? .bad : .good)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 20).padding(.vertical, 12)
            }
        }
        .foregroundColor(.text)
        .background(Color.panel.ignoresSafeArea())
        .alert(tr("Delete", "删除"), isPresented: Binding(
            get: { confirmDelete != nil }, set: { if !$0 { confirmDelete = nil } }), presenting: confirmDelete) { s in
            Button(tr("Delete", "删除"), role: .destructive) { model.delete(s) }
            Button(tr("Cancel", "取消"), role: .cancel) {}
        } message: { s in
            Text(s.url == nil
                ? tr("Delete “\(s.name)”? Your original file is kept.", "删除“\(s.name)”？原始文件不受影响。")
                : tr("Delete “\(s.name)” from this device? It can be downloaded again.",
                     "从这台设备删除“\(s.name)”？以后可以重新下载。"))
        }
    }

    private func row(_ s: Sound) -> some View {
        let job = model.soundJob?.id == s.id ? model.soundJob : nil
        let done = job?.done
        return HStack(spacing: 0) {
            Button { job == nil ? model.use(s) : model.stopDownload() } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(s.name).fontWeight(.medium)
                        Spacer(minLength: 12)
                        Text(state(s, job)).font(.subheadline.monospacedDigit()).foregroundColor(.accent).fixedSize()
                    }
                    Text(s.about).font(.footnote).foregroundColor(.faint).fixedSize(horizontal: false, vertical: true)
                    if let done { ProgressView(value: done).tint(.accent) }
                }
                .multilineTextAlignment(.leading)
                .padding(.horizontal, 12).padding(.vertical, 10)
                .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(model.soundJob != nil && job == nil)
            .accessibilityIdentifier("sound-\(s.id)")
            .accessibilityAddTraits(s.current ? .isSelected : [])
            if done != nil {
                IconButton(symbol: "xmark", label: tr("Stop", "停止"), size: 15) { model.stopDownload() }
            } else if s.path != nil, s.ready, job == nil {
                IconButton(symbol: "trash", label: tr("Delete “\(s.name)”", "删除“\(s.name)”"), size: 15) { confirmDelete = s }
                    .disabled(model.soundJob != nil)
            }
        }
        .background(RoundedRectangle(cornerRadius: 10)
            .fill(s.current ? Color(red: 38 / 255, green: 52 / 255, blue: 72 / 255) : .clear))
    }

    private func state(_ s: Sound, _ job: AppModel.SoundJob?) -> String {
        if let job { return job.done.map { "\(Int($0 * 100))%" } ?? tr("Loading…", "正在载入…") }
        if s.current { return tr("In use", "正在使用") }
        let size = "\(max(Int((Double(s.bytes) / 1e6).rounded()), 1)) MB"
        return s.ready ? "" : tr("Download \(size)", "下载 \(size)")
    }
}
