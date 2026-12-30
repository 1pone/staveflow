import SwiftUI

struct LibraryView: View {
    @ObservedObject var model: AppModel

    var body: some View {
        GeometryReader { g in
            let wide = g.size.width >= 700, narrow = g.size.width < 380
            VStack(spacing: 0) {
                HStack(spacing: narrow ? 4 : 12) {
                    Text("Staveflow").font(narrow ? .title3.bold() : .title2.bold()).foregroundColor(.accent).lineLimit(1).fixedSize()
                    if wide {
                        Text(tr("\(model.pieces.count) pieces", "\(model.pieces.count) 首"))
                            .foregroundColor(.faint)
                    }
                    Spacer(minLength: 0)
                    action("pianokeys", tr("Free play", "自由演奏"), text: g.size.width >= 440) { model.openFree() }
                    action("music.note", tr("Sound", "音色"), text: wide) { model.choosingSound = true }
                    action("square.and.arrow.down", tr("Import", "导入"), text: wide) { model.pickFiles() }
                    action("globe", tr("中文", "English"), text: wide) { model.toggleLanguage() }
                }
                .padding(.horizontal, narrow ? 12 : 20).padding(.vertical, 10)

                if wide {
                    columns(Text(tr("Title", "曲名")), Text(tr("Composer", "作曲")), Text(tr("Level", "难度")),
                            Text(tr("Length", "时长")), Text(tr("Source", "来源")))
                        .font(.footnote).foregroundColor(.faint)
                        .padding(.horizontal, 32).padding(.bottom, 6)
                }
                ScrollViewReader { scroll in
                    ScrollView {
                        LazyVStack(spacing: 4) {
                            ForEach(model.pieces) { p in row(p, wide: wide).id(p.id) }
                        }
                        .padding(.horizontal, 12)
                        Text(tr("Open .mid, .musicxml, .xml or .mxl files here, or share them from another app.",
                                "可导入 .mid、.musicxml、.xml、.mxl 文件，也可以从其他应用用“打开方式”传过来。"))
                            .font(.footnote).foregroundColor(.faint)
                            .multilineTextAlignment(.center)
                            .padding(24)
                    }
                    .onChange(of: model.selected) { i in scroll.scrollTo(i) }
                }
            }
        }
    }

    private func action(_ symbol: String, _ label: String, text: Bool, _ f: @escaping () -> Void) -> some View {
        Button(action: f) {
            HStack(spacing: 6) {
                Image(systemName: symbol)
                if text { Text(label).lineLimit(1) }
            }
            .font(.system(size: 15, weight: .medium))
            .padding(.horizontal, 12).frame(minWidth: 44, minHeight: 40)
            .background(RoundedRectangle(cornerRadius: 10).fill(Color.panel))
        }
        .buttonStyle(.plain)
        .fixedSize()
        .hoverEffect()
        .accessibilityLabel(label)
    }

    private func columns(_ title: some View, _ composer: some View, _ level: some View, _ length: some View,
                         _ source: some View) -> some View {
        HStack(spacing: 12) {
            title.frame(maxWidth: .infinity, alignment: .leading)
            composer.frame(width: 130, alignment: .leading)
            level.frame(width: 84, alignment: .leading)
            length.frame(width: 52, alignment: .trailing)
            source.frame(width: 90, alignment: .trailing)
        }
        .lineLimit(1)
    }

    private func row(_ p: Piece, wide: Bool) -> some View {
        Button { model.open(p.id) } label: {
            Group {
                if wide {
                    columns(Text(p.title).fontWeight(.medium), Text(p.composer).foregroundColor(.faint),
                            level(p), Text(mmss(p.seconds)).monospacedDigit().foregroundColor(.faint), source(p))
                } else {
                    HStack {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(p.title).fontWeight(.medium).lineLimit(2)
                            HStack(spacing: 10) {
                                if !p.composer.isEmpty { Text(p.composer) }
                                Text(mmss(p.seconds)).monospacedDigit()
                                level(p)
                            }
                            .font(.footnote).foregroundColor(.faint).lineLimit(1)
                        }
                        Spacer()
                        if p.imported { source(p) }
                    }
                }
            }
            .padding(.horizontal, 20)
            .frame(minHeight: 56)
            .background(RoundedRectangle(cornerRadius: 10)
                .fill(p.id == model.selected ? Color(red: 38 / 255, green: 52 / 255, blue: 72 / 255) : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .hoverEffect(.highlight)
        .accessibilityIdentifier("piece-\(p.id)")
        .contextMenu {
            if p.imported {
                Button(role: .destructive) { model.askDelete(p) } label: {
                    Label(tr("Delete", "删除"), systemImage: "trash")
                }
            }
        }
    }

    @ViewBuilder private func level(_ p: Piece) -> some View {
        if p.level > 0 {
            HStack(spacing: 3) {
                ForEach(1...5, id: \.self) { i in
                    Circle().fill(i <= p.level ? Color.accent : Color.line).frame(width: 7, height: 7)
                }
            }
            .accessibilityElement()
            .accessibilityLabel(tr("Level \(p.level) of 5", "难度 \(p.level)，共 5 级"))
        } else {
            Text("—").foregroundColor(.faint)
        }
    }

    @ViewBuilder private func source(_ p: Piece) -> some View {
        if p.imported {
            HStack(spacing: 2) {
                Text(tr("Imported", "导入")).font(.footnote).foregroundColor(.faint)
                // Highest priority over the row's own tap
                Image(systemName: "trash").font(.system(size: 14)).foregroundColor(.faint)
                    .frame(width: 32, height: 44).contentShape(Rectangle())
                    .highPriorityGesture(TapGesture().onEnded { model.askDelete(p) })
                    .accessibilityAddTraits(.isButton)
                    .accessibilityLabel(tr("Delete", "删除"))
            }
            .fixedSize()
        } else {
            Text(tr("Built-in", "内置")).font(.footnote).foregroundColor(.faint)
        }
    }
}
