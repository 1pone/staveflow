import SwiftUI

/// Browses the official library and downloads from it.
struct OfficialView: View {
    @ObservedObject var model: AppModel

    /// A piece, below the name of its collection if it is the first one there.
    private struct Row: Identifiable {
        var id: String { piece.id }
        var title: String?
        var piece: OfficialPiece
    }

    /// Not nested by collection: a lazy stack does not redraw the rows of an inner `ForEach`.
    private var rows: [Row] {
        var last = ""
        return model.foundOfficial.map { p in
            let title = "\(p.composer) · \(p.collection)"
            defer { last = title }
            return Row(title: title == last ? nil : title, piece: p)
        }
    }

    var body: some View {
        let rows = rows
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text(tr("Official library", "官方曲库")).font(.headline)
                if !model.official.isEmpty { Text(count(model.official.count)).foregroundColor(.faint) }
                Spacer()
                Button(tr("Done", "完成")) { model.browsing = false }
                    .font(.body.weight(.semibold)).foregroundColor(.accent).frame(minHeight: 44)
                    .accessibilityIdentifier("official-done")
            }
            .padding(.horizontal, 20).padding(.top, 10)
            search.padding(.horizontal, 20).padding(.vertical, 6)
            if let why = model.officialProblem {
                HStack(spacing: 12) {
                    Text((model.official.isEmpty ? tr("Could not load the list: ", "列表加载失败：")
                            : tr("This is the list from last time: ", "这是上次的列表：")) + why)
                        .font(.subheadline).foregroundColor(.bad)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button(tr("Try again", "重试")) { model.loadOfficial() }.buttonStyle(.bordered)
                }
                .padding(.horizontal, 20).padding(.vertical, 6)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(rows) { r in
                        if let title = r.title {
                            Text(title).font(.subheadline.weight(.semibold)).foregroundColor(.accent)
                                .padding(.horizontal, 12).padding(.top, 14)
                                .accessibilityAddTraits(.isHeader)
                        }
                        row(r.piece)
                    }
                    if rows.isEmpty, model.officialProblem == nil {
                        Text(!model.official.isEmpty ? tr("Nothing found", "没有找到")
                            : model.officialLoading ? tr("Loading the list…", "正在载入列表…")
                            : tr("There are no pieces yet.", "还没有乐曲。"))
                            .foregroundColor(.faint).frame(maxWidth: .infinity).padding(24)
                    }
                }
                .padding(.horizontal, 8).padding(.bottom, 12)
            }
            .dismissesKeyboard()
            // Messages on the library are behind this sheet
            if let t = model.toast {
                Text(t.text).font(.subheadline).foregroundColor(t.bad ? .bad : .good)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 20).padding(.vertical, 12)
            }
        }
        .foregroundColor(.text)
        .background(Color.panel.ignoresSafeArea())
    }

    private var search: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundColor(.faint)
            TextField(tr("Title, composer, nickname or op9 no2", "曲名、作曲家、俗称或 op9 no2"), text: $model.officialQuery)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .submitLabel(.search)
                .frame(minHeight: 44)
                .accessibilityIdentifier("official-search")
            if !model.officialQuery.isEmpty {
                Button { model.officialQuery = "" } label: {
                    Image(systemName: "xmark.circle.fill").foregroundColor(.faint)
                        .frame(width: 32, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("Clear", "清空"))
            }
        }
        .padding(.leading, 12).padding(.trailing, 4)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.back))
    }

    private func row(_ p: OfficialPiece) -> some View {
        let done = model.officialJob?.id == p.id ? model.officialJob?.done : nil
        return HStack(spacing: 0) {
            Button { model.take(p) } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(p.title).fontWeight(.medium)
                        Spacer(minLength: 12)
                        Text(done.map { "\(Int($0 * 100))%" }
                            ?? (p.piece == nil ? "\((p.bytes + 999) / 1000) KB" : tr("In your library", "已在曲库")))
                            .font(.subheadline.monospacedDigit())
                            .foregroundColor(done == nil && p.piece == nil ? .faint : .accent).fixedSize()
                    }
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Level(n: p.level)
                        Text("\(p.license) · \(p.credit)").fixedSize(horizontal: false, vertical: true)
                    }
                    .font(.footnote).foregroundColor(.faint)
                    if let done { ProgressView(value: done).tint(.accent) }
                }
                .multilineTextAlignment(.leading)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(model.officialJob != nil && done == nil)
            .hoverEffect(.highlight)
            .accessibilityIdentifier(p.id)
            if done != nil {
                IconButton(symbol: "xmark", label: tr("Stop", "停止"), size: 15) { model.take(p) }
            }
        }
    }
}
