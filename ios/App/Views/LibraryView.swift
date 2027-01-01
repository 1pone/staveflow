import SwiftUI

struct LibraryView: View {
    @ObservedObject var model: AppModel

    var body: some View {
        GeometryReader { g in
            let wide = g.size.width >= 700, narrow = g.size.width < 380
            // A phone on its side with the keyboard up: leave the room to the results
            let low = model.searching && g.size.height < 300
            let rows = model.rows
            VStack(spacing: 0) {
                if !low {
                    HStack(spacing: narrow ? 4 : 12) {
                        Text("Staveflow").font(narrow ? .title3.bold() : .title2.bold()).foregroundColor(.accent).lineLimit(1).fixedSize()
                        if wide { Text(count(model.pieces.count)).foregroundColor(.faint) }
                        Spacer(minLength: 0)
                        action("pianokeys", tr("Free play", "自由演奏"), text: g.size.width >= 440) { model.openFree() }
                        action("music.note", tr("Sound", "音色"), text: wide) { model.choosingSound = true }
                        action("square.and.arrow.down", tr("Import", "导入"), text: wide) { model.pickFiles() }
                        action("globe", tr("中文", "English"), text: wide) { model.toggleLanguage() }
                    }
                    .padding(.horizontal, narrow ? 12 : 20).padding(.top, 10)
                }
                HStack(spacing: narrow ? 4 : 12) {
                    search
                    action("books.vertical", tr("Official library", "官方曲库"), text: wide) { model.openOfficial() }
                    action("folder.badge.plus", tr("New folder", "新建文件夹"), text: wide) { model.newFolder() }
                }
                .padding(.horizontal, narrow ? 12 : 20).padding(.vertical, 10)

                if let i = model.folder, !model.filtering {
                    HStack(spacing: 12) {
                        BackButton { model.openFolder(nil) }
                        Text(model.folders[i]).font(.headline).lineLimit(1).accessibilityAddTraits(.isHeader)
                        IconButton(symbol: "pencil", label: tr("Rename the folder", "文件夹改名"), size: 15) { model.editing = .folder(i) }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, narrow ? 12 : 20)
                }
                if wide, !low {
                    columns(Text(tr("Title", "曲名")), Text(tr("Composer", "作曲")), Text(tr("Level", "难度")),
                            Text(tr("Length", "时长")),
                            Text(model.filtering ? tr("Folder", "文件夹") : tr("Source", "来源")))
                        .font(.footnote).foregroundColor(.faint)
                        .padding(.horizontal, 32).padding(.bottom, 6)
                }
                ScrollViewReader { scroll in
                    // A list, for the system's own swipe to the left
                    List {
                        ForEach(Array(rows.enumerated()), id: \.element) { i, r in
                            row(r, selected: i == model.selected, wide: wide).id(r)
                                .listRowInsets(EdgeInsets(top: 2, leading: 12, bottom: 2, trailing: 12))
                        }
                        .bare()
                        VStack(spacing: 20) {
                            if rows.isEmpty { empty }
                            if model.hidden > 0, model.folder == nil, !model.filtering {
                                Button(tr("Restore built-in pieces (\(model.hidden))", "恢复内置乐曲（\(model.hidden) 首）")) {
                                    model.restoreBuiltins()
                                }
                                .buttonStyle(.bordered)
                                .accessibilityIdentifier("restore")
                            }
                            if !model.filtering {
                                Text(tr("Open .mid, .musicxml, .xml or .mxl files here, or share them from another app.",
                                        "可导入 .mid、.musicxml、.xml、.mxl 文件，也可以从其他应用用“打开方式”传过来。"))
                                    .font(.footnote).foregroundColor(.faint)
                                    .multilineTextAlignment(.center)
                            }
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.horizontal, 24).padding(.vertical, 20)
                        .bare()
                    }
                    .listStyle(.plain)
                    .clearBackground()
                    .dismissesKeyboard()
                    .onChange(of: model.selected) { i in
                        let rows = model.rows
                        if rows.indices.contains(i) { scroll.scrollTo(rows[i]) }
                    }
                }
            }
        }
    }

    private var search: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundColor(.faint)
            SearchField(model: model, text: model.query, hint: tr("Title, composer or folder", "曲名、作曲或文件夹"))
            if !model.query.isEmpty {
                Button { model.search("") } label: {
                    Image(systemName: "xmark.circle.fill").foregroundColor(.faint)
                        .frame(width: 32, height: 40).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("Clear", "清空"))
                .accessibilityIdentifier("search-clear")
            }
        }
        .padding(.leading, 12).padding(.trailing, 4)
        .frame(minHeight: 40)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.panel))
        .contentShape(Rectangle())
        .onTapGesture { model.focusSearch() }
    }

    private var empty: some View {
        Text(model.filtering ? tr("Nothing found", "没有找到")
            : model.folder != nil ? tr("This folder is empty. Import scores here, or edit a piece to move it.",
                                       "文件夹是空的。可以在这里导入乐谱，或编辑一首乐曲把它移进来。")
            : tr("The library is empty.", "曲库是空的。"))
            .foregroundColor(.faint).multilineTextAlignment(.center).padding(24)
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

    private func row(_ r: Row, selected: Bool, wide: Bool) -> some View {
        Button { model.open(r) } label: {
            Group {
                switch r {
                case .folder(let i): folder(i, wide: wide)
                case .piece(let i): piece(model.pieces[i], wide: wide)
                }
            }
            .padding(.horizontal, 20)
            .frame(minHeight: 56)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id(r))
        .background(RoundedRectangle(cornerRadius: 10)
            .fill(selected ? Color(red: 38 / 255, green: 52 / 255, blue: 72 / 255) : .clear))
        .hoverEffect(.highlight)
        .contextMenu { tools(r) }
        .swipeActions(edge: .trailing) {
            // Not .destructive: the row would leave before the question is answered
            Button { model.confirmDelete = r } label: { Label(tr("Delete", "删除"), systemImage: "trash") }.tint(.red)
            Button { model.editing = r } label: { Label(editing(r), systemImage: "pencil") }.tint(.blue)
        }
    }

    private func id(_ r: Row) -> String {
        switch r {
        case .folder(let i): return "folder-\(i)"
        case .piece(let i): return "piece-\(i)"
        }
    }

    private func editing(_ r: Row) -> String {
        if case .folder = r { return tr("Rename", "改名") } else { return tr("Edit", "编辑") }
    }

    @ViewBuilder private func tools(_ r: Row) -> some View {
        Button { model.editing = r } label: { Label(editing(r), systemImage: "pencil") }
        Button(role: .destructive) { model.confirmDelete = r } label: { Label(tr("Delete", "删除"), systemImage: "trash") }
    }

    private func folder(_ i: Int, wide: Bool) -> some View {
        let n = Text(count(model.pieces.filter { $0.folder == i }.count)).foregroundColor(.faint)
        let title = HStack(spacing: 10) {
            Image(systemName: "folder")
            Text(model.folders[i]).fontWeight(.medium).lineLimit(2)
        }.foregroundColor(.accent)
        return Group {
            if wide { columns(title, n, Text(""), Text(""), Text("")) } else {
                HStack {
                    title
                    Spacer()
                    n.font(.footnote)
                }
            }
        }
    }

    @ViewBuilder private func piece(_ p: Piece, wide: Bool) -> some View {
        let place = model.filtering ? p.folder.map { model.folders[$0] } : nil
        if wide {
            columns(Text(p.title).fontWeight(.medium), Text(p.composer).foregroundColor(.faint),
                    Level(n: p.level), Text(mmss(p.seconds)).monospacedDigit().foregroundColor(.faint),
                    Text(model.filtering ? place ?? "" : p.imported ? tr("Imported", "导入") : tr("Built-in", "内置"))
                        .font(.footnote).foregroundColor(.faint))
        } else {
            VStack(alignment: .leading, spacing: 3) {
                Text(p.title).fontWeight(.medium).lineLimit(2).multilineTextAlignment(.leading)
                HStack(spacing: 10) {
                    if !p.composer.isEmpty { Text(p.composer) }
                    Text(mmss(p.seconds)).monospacedDigit()
                    Level(n: p.level)
                    if let place { Label(place, systemImage: "folder").labelStyle(.titleAndIcon) }
                }
                .font(.footnote).foregroundColor(.faint).lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

func count(_ n: Int) -> String { n == 1 ? tr("1 piece", "1 首") : tr("\(n) pieces", "\(n) 首") }

struct Level: View {
    var n: Int

    var body: some View {
        if n > 0 {
            HStack(spacing: 3) {
                ForEach(1...5, id: \.self) { i in
                    Circle().fill(i <= n ? Color.accent : Color.line).frame(width: 7, height: 7)
                }
            }
            .accessibilityElement()
            .accessibilityLabel(tr("Level \(n) of 5", "难度 \(n)，共 5 级"))
        } else {
            Text("—").foregroundColor(.faint)
        }
    }
}

/// UIKit, because on an iPad with a keyboard @FocusState reports for a moment that the cursor is
/// gone when it is not.
private struct SearchField: UIViewRepresentable {
    let model: AppModel
    var text: String
    var hint: String

    func makeCoordinator() -> Coordinator { Coordinator(model) }

    func makeUIView(context: Context) -> UITextField {
        let f = UITextField()
        f.font = .systemFont(ofSize: 16)
        f.textColor = UIColor(Color.text)
        f.autocorrectionType = .no
        f.autocapitalizationType = .none
        f.spellCheckingType = .no
        f.returnKeyType = .search
        f.accessibilityIdentifier = "search"
        f.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        f.setContentHuggingPriority(.required, for: .vertical)
        f.delegate = context.coordinator
        f.addTarget(context.coordinator, action: #selector(Coordinator.changed), for: .editingChanged)
        model.focusSearch = { [weak f] in f?.becomeFirstResponder() }
        model.leaveSearch = { [weak f] in f?.resignFirstResponder() }
        model.composing = { [weak f] in f?.markedTextRange != nil }
        return f
    }

    func updateUIView(_ f: UITextField, context: Context) {
        // Not while an input method is composing: that would throw its text away
        if f.text != text, f.markedTextRange == nil || text.isEmpty { f.text = text }
        f.attributedPlaceholder = NSAttributedString(string: hint, attributes: [.foregroundColor: UIColor(Color.faint)])
    }

    static func dismantleUIView(_ f: UITextField, coordinator: Coordinator) {
        f.resignFirstResponder()
        if coordinator.model.searching { coordinator.model.searching = false }
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        let model: AppModel
        init(_ model: AppModel) { self.model = model }

        @objc func changed(_ f: UITextField) { model.search(f.text ?? "") }
        func textFieldDidBeginEditing(_ f: UITextField) { model.searching = true }
        func textFieldDidEndEditing(_ f: UITextField) { model.searching = false }

        func textFieldShouldReturn(_ f: UITextField) -> Bool {
            f.resignFirstResponder()
            // With the keyboard on the screen, Search only puts it away
            let rows = model.rows
            if model.hasKeyboard, rows.indices.contains(model.selected) { model.open(rows[model.selected]) }
            return false
        }
    }
}

extension View {
    /// A row of the list without its usual look.
    func bare() -> some View { listRowBackground(Color.clear).listRowSeparator(.hidden) }

    @ViewBuilder func clearBackground() -> some View {
        // Before iOS 16 see AppDelegate
        if #available(iOS 16, *) { scrollContentBackground(.hidden) } else { self }
    }

    @ViewBuilder func dismissesKeyboard() -> some View {
        if #available(iOS 16, *) { scrollDismissesKeyboard(.immediately) } else { self }
    }
}
