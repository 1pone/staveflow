import SwiftUI

/// Changes a piece, or names a folder.
struct EditView: View {
    @ObservedObject var model: AppModel
    let row: Row
    // Copies, so that the sheet keeps its text while it closes
    @State private var title = ""
    @State private var composer = ""
    @State private var level = 0
    @State private var folder = Place.none
    @State private var name = ""
    @State private var why: String?
    @State private var confirmDelete: Row?
    @FocusState private var naming: Bool

    private enum Place: Hashable { case none, old(String), new }

    init(model: AppModel, row: Row) {
        self.model = model
        self.row = row
        switch row {
        case .piece(let i) where model.pieces.indices.contains(i):
            let p = model.pieces[i]
            _title = State(initialValue: p.title)
            _composer = State(initialValue: p.composer)
            _level = State(initialValue: p.level)
            _folder = State(initialValue: p.folder.map { .old(model.folders[$0]) } ?? .none)
        case .folder(let i) where model.folders.indices.contains(i):
            _name = State(initialValue: model.folders[i])
        default: break
        }
    }

    private var isPiece: Bool { if case .piece = row { return true } else { return false } }
    private var isNew: Bool { row == .folder(-1) }
    private var needsName: Bool { !isPiece || folder == .new }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button(tr("Cancel", "取消")) { model.editing = nil }.accessibilityIdentifier("edit-cancel")
                Spacer()
                Text(isPiece ? tr("Edit", "编辑") : isNew ? tr("New folder", "新建文件夹") : tr("Rename the folder", "文件夹改名"))
                    .font(.headline).foregroundColor(.text)
                Spacer()
                Button(tr("Save", "保存"), action: save).font(.body.weight(.semibold))
                    .disabled(needsName && name.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("edit-save")
            }
            .foregroundColor(.accent)
            .frame(minHeight: 44)
            .padding(.horizontal, 20).padding(.top, 10)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if isPiece { piece } else { nameField(tr("Name", "名称")) }
                    if let why { Text(why).font(.subheadline).foregroundColor(.bad) }
                    if !isNew {
                        Button(role: .destructive) { confirmDelete = row } label: {
                            Label(tr("Delete…", "删除…"), systemImage: "trash").foregroundColor(.bad)
                                .frame(minHeight: 44).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("edit-delete")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20).padding(.vertical, 12)
            }
        }
        .foregroundColor(.text)
        .background(Color.panel.ignoresSafeArea())
        .tint(.accent)
        .onAppear {
            // Earlier the sheet is still on its way and the field cannot take the cursor
            if !isPiece { DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { naming = true } }
        }
        .confirmDelete($confirmDelete, model) {
            model.editing = nil
            model.delete($0)
        }
    }

    @ViewBuilder private var piece: some View {
        labelled(tr("Title", "曲名")) {
            field(tr("The title in the file", "用文件里的曲名"), $title).accessibilityIdentifier("edit-title")
        }
        labelled(tr("Composer", "作曲")) { field("", $composer).accessibilityIdentifier("edit-composer") }
        labelled(tr("Level", "难度")) {
            HStack(spacing: 6) {
                ForEach(0...5, id: \.self) { n in
                    Button { level = n } label: {
                        Text(n == 0 ? tr("None", "无") : "\(n)")
                            .font(.body.weight(level == n ? .bold : .regular))
                            .foregroundColor(level == n ? .back : .text)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .background(RoundedRectangle(cornerRadius: 10).fill(level == n ? Color.accent : .line))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("level-\(n)")
                    .accessibilityAddTraits(level == n ? .isSelected : [])
                }
            }
        }
        labelled(tr("Folder", "文件夹")) {
            Menu {
                Picker("", selection: $folder) {
                    Text(tr("None", "无")).tag(Place.none)
                    ForEach(model.folders, id: \.self) { Text($0).tag(Place.old($0)) }
                    Text(tr("New folder…", "新建文件夹…")).tag(Place.new)
                }
            } label: {
                HStack {
                    Text(folderName).lineLimit(1)
                    Spacer()
                    Image(systemName: "chevron.up.chevron.down").font(.footnote).foregroundColor(.faint)
                }
                .foregroundColor(.text)
                .boxed()
            }
            .accessibilityLabel(tr("Folder: ", "文件夹：") + folderName)
            .accessibilityIdentifier("edit-folder")
            .onChange(of: folder) { if $0 == .new { DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { naming = true } } }
            if folder == .new { nameField(tr("Name of the new folder", "新文件夹的名称")) }
        }
    }

    private var folderName: String {
        switch folder {
        case .none: return tr("None", "无")
        case .old(let f): return f
        case .new: return tr("New folder…", "新建文件夹…")
        }
    }

    private func nameField(_ hint: String) -> some View {
        field(hint, $name).focused($naming).accessibilityIdentifier("folder-name")
    }

    private func field(_ hint: String, _ text: Binding<String>) -> some View {
        TextField(hint, text: text)
            .autocorrectionDisabled()
            .submitLabel(.done)
            .onSubmit { if !isPiece { save() } }
            .boxed()
    }

    private func labelled(_ name: String, @ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(name).font(.footnote).foregroundColor(.faint)
            content()
        }
    }

    private func save() {
        switch row {
        case .piece(let i):
            let place: String?
            switch folder {
            case .none: place = nil
            case .old(let f): place = f
            case .new: place = name
            }
            why = model.savePiece(i, title: title, composer: composer, level: level, folder: place)
        case .folder(let i): why = model.saveFolder(i, name: name)
        }
    }
}

private extension View {
    func boxed() -> some View {
        padding(.horizontal, 12).frame(minHeight: 46)
            .background(RoundedRectangle(cornerRadius: 10).fill(Color.back))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.line))
    }
}
