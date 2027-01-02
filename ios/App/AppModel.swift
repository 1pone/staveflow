import QuartzCore
import StaveflowCore
import SwiftUI

struct Piece: Identifiable, Equatable {
    var id: Int
    var title: String
    var composer: String
    var level: Int
    var imported: Bool
    var seconds: Double
    /// Index of its folder.
    var folder: Int?
}

/// A line of the library: indices of `folders` or `pieces`. A folder of -1 is a new one.
enum Row: Hashable, Identifiable {
    case folder(Int), piece(Int)
    var id: Self { self }
}

struct Sound: Identifiable, Equatable {
    var id: Int
    var name: String
    var about: String
    /// Where its file is or will be; nil for the built-in one.
    var path: String?
    /// Where to download it.
    var url: URL?
    var bytes: Int64
    /// The file is on this device.
    var ready: Bool
    var current: Bool
}

/// A piece of the official library.
struct OfficialPiece: Identifiable, Equatable {
    /// Its path there; the same piece keeps it in a newer list.
    var id: String
    var index: Int
    var title: String
    var composer: String
    var collection: String
    var license: String
    var credit: String
    var level: Int
    var bytes: Int64
    var url: URL?
    /// Its index in `pieces`, once it is there.
    var piece: Int?
}

/// What the controls show while a score plays; only published when something changes.
struct PlayInfo: Equatable {
    var title = "", composer = ""
    var playing = false
    var measure = 0, measures = 0
    var bpm = 0, speed = 100
    var window = 3.0
    var muteRight = false, muteLeft = false, metronome = false
    var loop = 0
    var loopStart = 0.0, loopEnd = 0.0
    var end = 0.0
}

struct FreeInfo: Equatable {
    var base = 48
    var bpm = 90
    var metronome = false, sustain = false, hasNotes = false
}

/// The same for the full screen score.
struct ReadInfo: Equatable {
    var following = true
    var page = 0, pages = 0
}

/// The position, apart from the rest because it changes many times a second.
final class PlayClock: ObservableObject {
    @Published var pos = 0.0
}

/// Owns the engine and connects it to sound, MIDI and the interface. Main thread only.
final class AppModel: ObservableObject {
    enum Screen { case library, play, free }

    @Published private(set) var screen = Screen.library
    @Published private(set) var pieces: [Piece] = []
    @Published private(set) var folders: [String] = []
    /// The open folder.
    @Published private(set) var folder: Int?
    @Published private(set) var query = ""
    /// Index in `rows`.
    @Published private(set) var selected = 0
    /// Built-in pieces that were deleted.
    @Published private(set) var hidden = 0
    /// The sheet to change a piece or name a folder is open.
    @Published var editing: Row?
    /// The cursor is in the search field.
    @Published var searching = false {
        didSet { if oldValue, !searching { DispatchQueue.main.async { self.takeKeys() } } }
    }
    @Published private(set) var play = PlayInfo()
    /// Counts the pieces that were opened: each needs its own stage.
    @Published private(set) var opened = 0
    @Published private(set) var free = FreeInfo()
    @Published private(set) var volume = 80
    @Published private(set) var devices: [String] = []
    @Published private(set) var toast: (text: String, bad: Bool)?
    @Published private(set) var chinese = false
    @Published var confirmDelete: Row?
    @Published private(set) var sounds: [Sound] = []
    /// A sound on its way: downloaded so far (0...1), or nil while the engine reads it. The id
    /// is -1 for a file being imported.
    struct SoundJob: Equatable { var id: Int, done: Double? }
    @Published private(set) var soundJob: SoundJob?
    /// The sheet to choose a sound is open.
    @Published var choosingSound = false
    /// The sheet of the official library is open.
    @Published var browsing = false
    @Published private(set) var official: [OfficialPiece] = []
    @Published var officialQuery = ""
    @Published private(set) var officialLoading = false
    /// Why the list could not be updated.
    @Published private(set) var officialProblem: String?
    /// On its way: downloaded so far (0...1).
    struct OfficialJob: Equatable { var id: String, done: Double }
    @Published private(set) var officialJob: OfficialJob?
    /// A computer keyboard is attached: its keys are printed on the piano.
    @Published var hasKeyboard = false {
        didSet { if hasKeyboard, !oldValue, active { nowPlaying.clear() } }
    }
    /// The controls under a score are folded away, which leaves more room for the staff.
    @Published var folded = UserDefaults.standard.bool(forKey: "controlsFolded") {
        didSet { UserDefaults.standard.set(folded, forKey: "controlsFolded") }
    }
    /// The score fills the screen.
    @Published private(set) var reading = false
    @Published private(set) var read = ReadInfo()
    /// The cursor goes where the user plays.
    @Published private(set) var listening = UserDefaults.standard.bool(forKey: "listening") {
        didSet { UserDefaults.standard.set(listening, forKey: "listening") }
    }
    /// In pages, or as one long strip.
    @Published private(set) var readPaged = UserDefaults.standard.object(forKey: "readPaged") as? Bool ?? true {
        didSet { UserDefaults.standard.set(readPaged, forKey: "readPaged") }
    }
    /// Size of the music that was asked for, 1 being usual for the screen.
    @Published private(set) var readZoom = UserDefaults.standard.object(forKey: "readZoom") as? Double ?? 1 {
        didSet { UserDefaults.standard.set(readZoom, forKey: "readZoom") }
    }
    /// The size it has: whole pixels, and small enough for a line to fit.
    @Published private(set) var readSize = 1.0
    let clock = PlayClock()

    /// Shows the file picker; set by the root view controller.
    var pickFiles: () -> Void = {}
    /// Puts the cursor into the search field and takes it away; set by the field.
    var focusSearch: () -> Void = {}
    var leaveSearch: () -> Void = {}
    /// An input method is offering words in the search field.
    var composing: () -> Bool = { false }
    /// Makes the hardware keyboard work again after a text field had it; set by the root view controller.
    var takeKeys: () -> Void = {}
    /// Redraws the stage; set by the stage view while it is on screen.
    var wakeStage: (() -> Void)?
    weak var stage: UIView?

    let home: String
    let app: OpaquePointer
    let audio: AudioOutput
    private let midi: MIDIInput
    private var toastTimer: Timer?
    private var download: SoundDownload?
    private var listDownload: SoundDownload?
    private var pieceDownload: SoundDownload?
    private let nowPlaying = NowPlaying()
    /// Index of the open piece.
    private var current = 0
    /// The open piece has been played, so the system shows it in its player.
    private var started = false
    /// The app has the attention of the user; not under Control Center, for one.
    private var active = true
    /// No frames are drawn. This timer moves the music along instead.
    private var heart: Timer?
    var inBackground: Bool { heart != nil }
    private var resting: DispatchWorkItem?
    private var resumeLater = false
    private var typing: [Int: UInt8] = [:]
    private var shownPos = -1.0
    private var scrubbing = false

    init() throws {
        home = Storage.home()
        Lang.start(home: home)
        var render: OpaquePointer?, port: OpaquePointer?, error: UnsafeMutablePointer<CChar>?
        guard let a = sf_app_new(home, UInt32(AudioOutput.sampleRate), &render, &port, &error),
              let render, let port
        else { throw EngineError(message: Self.take(error)) }
        app = a
        // The engine lives as long as the process, so these pointers stay valid on every thread
        audio = AudioOutput(render: render)
        midi = MIDIInput(midi: port)
        chinese = Lang.zh
        volume = Int(sf_volume(app))
        reload()
        if let s = sf_library_broken(app) {
            say(tr("Could not read: ", "以下乐谱读取失败：") + Self.take(s), bad: true)
        }
        listSounds()
        if let s = sf_sound_problem(app) { say(Self.take(s), bad: true) }
        audio.onInterrupt = { [weak self] mayResume in
            guard let self else { return }
            let later = mayResume && (play.playing || resumeLater)
            setPlaying(false)
            resumeLater = later
        }
        audio.onResume = { [weak self] in
            guard let self, resumeLater else { return }
            setPlaying(true)
        }
        nowPlaying.onCommand = { [weak self] in self?.obey($0) ?? false }
        audio.onError = { [weak self] in
            self?.say(tr("No sound: ", "无法发声：") + $0, bad: true)
        }
        sf_read_listen(app, listening)
        midi.onMessage = { [weak self] in self?.changed() }
        midi.onChange = { [weak self] names, lost in
            guard let self else { return }
            if lost { sf_midi_lost(app, CACurrentMediaTime()) }
            devices = names
            say(names.isEmpty ? tr("MIDI device disconnected", "MIDI 设备已断开")
                : tr("MIDI connected: ", "已连接 MIDI：") + names.joined(separator: tr(", ", "、")))
            changed()
        }
        midi.scan()
    }

    struct EngineError: Error { var message: String }

    private static func take(_ s: UnsafeMutablePointer<CChar>?) -> String {
        guard let s else { return tr("Unknown error", "未知错误") }
        defer { sf_string_free(s) }
        return String(cString: s)
    }

    func activate() {
        active = true
        if hasKeyboard { nowPlaying.clear() }
        resting?.cancel()
        // Starting again would disturb what is playing
        if audio.running { audio.measure() } else { audio.start() }
    }

    func resign() {
        active = false
        releaseAll()
        changed()
        rest()
    }

    /// A piece that has been started behaves like one in any music player: it plays on, or waits
    /// for the button on the lock screen. Otherwise the sound is given back to other apps.
    func enterBackground() {
        active = false
        releaseAll()
        guard started else {
            audio.stop()
            return
        }
        heart?.invalidate()
        let t = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in self?.changed() }
        RunLoop.main.add(t, forMode: .common)
        heart = t
        rest()
    }

    func enterForeground() {
        heart?.invalidate()
        heart = nil
        if !audio.running { audio.start() }
        changed()
    }

    /// While the app is not in front and nothing plays, the sound stops altogether: the system
    /// takes silence for music and would show the wrong button, and the app could not sleep.
    private func rest() {
        resting?.cancel()
        guard !active, started, !play.playing, audio.running else { return }
        let w = DispatchWorkItem { [weak self] in
            guard let self, !active, !play.playing else { return }
            audio.pause()
        }
        resting = w
        // The last notes ring out
        DispatchQueue.main.asyncAfter(deadline: .now() + (clock.pos >= play.end ? 3 : 0.8), execute: w)
    }

    /// From the lock screen, Control Center or headphones.
    func obey(_ c: NowPlaying.Command) -> Bool {
        guard screen == .play else { return false }
        switch c {
        case .play: return start()
        case .pause: setPlaying(false)
        case .toggle: if play.playing { setPlaying(false) } else { return start() }
        case .next: return skip(1)
        case .previous:
            // As everywhere: back to the start first
            if clock.pos > 3 { toStart() } else { return skip(-1) }
        case .seek(let s): sf_seek(app, s); changed()
        }
        return true
    }

    private func start() -> Bool {
        setPlaying(true)
        if !audio.running { setPlaying(false) }
        return play.playing
    }

    /// The next piece (or the one before) of the same folder, and from the last one to the first.
    /// It goes on as this one was: playing or not, full screen or not.
    private func skip(_ d: Int) -> Bool {
        guard pieces.indices.contains(current) else { return false }
        let list = pieces.indices.filter { pieces[$0].folder == pieces[current].folder }
        guard let at = list.firstIndex(of: current) else { return false }
        let was = (playing: play.playing, reading: reading)
        open(list[(at + d + list.count) % list.count])
        started = true
        if was.reading { openReader() }
        if was.playing { return start() }
        publish()
        return true
    }

    func say(_ text: String, bad: Bool = false) {
        toast = (text, bad)
        toastTimer?.invalidate()
        toastTimer = .scheduledTimer(withTimeInterval: bad ? 8 : 4, repeats: false) { [weak self] _ in
            self?.toast = nil
        }
    }

    // MARK: Library

    private func reload() {
        pieces = (0..<sf_library_count(app)).compactMap { i in
            var it = SFItem()
            guard sf_library_item(app, i, &it) else { return nil }
            return Piece(id: i, title: String(cString: it.title), composer: String(cString: it.composer),
                         level: Int(it.level), imported: it.imported, seconds: it.seconds,
                         folder: it.folder < 0 ? nil : Int(it.folder))
        }
        let open = folder.map { folders[$0] }
        folders = (0..<sf_folder_count(app)).compactMap { sf_folder_name(app, $0).map { String(cString: $0) } }
        folder = open.flatMap { folders.firstIndex(of: $0) }
        hidden = sf_library_hidden(app)
        select(selected)
    }

    var filtering: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    /// While searching everything that fits; otherwise the folders, then the pieces in none of
    /// them, or those in the open folder.
    var rows: [Row] {
        if filtering { return pieces.indices.filter { sf_library_matches(app, $0, query) }.map { .piece($0) } }
        let here = pieces.indices.filter { pieces[$0].folder == folder }.map { Row.piece($0) }
        return folder == nil ? folders.indices.map { .folder($0) } + here : here
    }

    /// The nearest line there is.
    private func select(_ i: Int) {
        let i = max(min(i, rows.count - 1), 0)
        if i != selected { selected = i }
    }

    /// Goes to where the piece is listed and selects it.
    private func reveal(_ i: Int) {
        if !rows.contains(.piece(i)) {
            query = ""
            folder = pieces[i].folder
        }
        select(rows.firstIndex(of: .piece(i)) ?? 0)
    }

    func search(_ text: String) {
        guard text != query else { return }
        query = text
        select(0)
    }

    func openFolder(_ i: Int?) {
        let old = folder
        folder = i
        query = ""
        select(i == nil ? old ?? 0 : 0)
    }

    func open(_ r: Row) {
        switch r {
        case .piece(let i): open(i)
        case .folder(let i): openFolder(i)
        }
    }

    /// Returns the index in the library, or nil after telling the user what went wrong.
    @discardableResult
    func importFile(_ url: URL) -> Int? {
        if ["sf2", "sf3"].contains(url.pathExtension.lowercased()) {
            importSound(url)
            return nil
        }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        // The file may still be in iCloud: the coordinator fetches it first
        var result: Int64 = -1, isNew = false
        var error: UnsafeMutablePointer<CChar>?, problem: NSError?
        NSFileCoordinator().coordinate(readingItemAt: url, options: .withoutChanges, error: &problem) {
            result = sf_library_import(app, $0.path, &isNew, &error)
        }
        guard result >= 0 else {
            let why = problem?.localizedDescription ?? Self.take(error)
            say(tr("Import failed: ", "导入失败：") + why, bad: true)
            return nil
        }
        reload()
        let i = Int(result)
        // Imported while a folder is open: it goes there
        if isNew, let folder {
            let p = pieces[i]
            if let why = edit(i, title: p.title, composer: p.composer, level: p.level, folder: folders[folder]) {
                say(why, bad: true)
            }
        }
        reveal(i)
        let t = pieces[i].title
        say(isNew ? tr("Imported “\(t)”", "已导入《\(t)》") : tr("“\(t)” is already in the library", "《\(t)》已在曲库中"))
        return i
    }

    /// "Open in" from another app: import and start right away.
    func openFile(_ url: URL) {
        editing = nil
        confirmDelete = nil
        browsing = false
        if let i = importFile(url) { open(i) }
    }

    /// Returns what went wrong, for the user.
    private func edit(_ i: Int, title: String, composer: String, level: Int, folder: String?) -> String? {
        var error: UnsafeMutablePointer<CChar>?
        let ok = sf_library_edit(app, i, title, composer, UInt8(level), folder, &error)
        reload()
        return ok ? nil : Self.take(error)
    }

    /// Changes what the library shows, not the file. Returns what went wrong, for the user.
    func savePiece(_ i: Int, title: String, composer: String, level: Int, folder: String?) -> String? {
        if let why = edit(i, title: title, composer: composer, level: level, folder: folder) { return why }
        editing = nil
        // Follows the piece only if it is still in sight
        if let r = rows.firstIndex(of: .piece(i)) { select(r) }
        say(tr("Saved", "已保存"))
        return nil
    }

    /// -1 makes a new folder. Returns what went wrong, for the user.
    func saveFolder(_ i: Int, name: String) -> String? {
        var error: UnsafeMutablePointer<CChar>?
        let at = Int(i < 0 ? sf_folder_add(app, name, &error) : sf_folder_rename(app, i, name, &error))
        let inside = folder != nil
        reload()
        guard at >= 0 else { return Self.take(error) }
        editing = nil
        query = ""
        if inside { folder = at } else { select(at) }
        say(tr("Saved", "已保存"))
        return nil
    }

    /// Folders are not nested: a new one belongs to the first page.
    func newFolder() {
        if folder != nil { openFolder(nil) }
        editing = .folder(-1)
    }

    func restoreBuiltins() {
        var error: UnsafeMutablePointer<CChar>?
        let ok = sf_library_restore(app, &error)
        reload()
        if ok { say(tr("The built-in pieces are back", "已恢复内置乐曲")) } else { say(Self.take(error), bad: true) }
    }

    /// The question before `delete`.
    func deleting(_ r: Row) -> String {
        switch r {
        case .folder(let i) where folders.indices.contains(i):
            return tr("Delete the folder “\(folders[i])”? Its pieces stay in the library.",
                      "删除文件夹“\(folders[i])”？里面的乐曲会回到首页。")
        case .piece(let i) where pieces.indices.contains(i):
            let t = pieces[i].title
            return pieces[i].imported
                ? tr("Remove “\(t)” from the library? Your original file is kept.", "从曲库删除《\(t)》？原始文件不受影响。")
                : tr("Remove “\(t)” from the library? You can restore it at the end of the list.",
                     "从曲库删除《\(t)》？以后可以在列表末尾恢复。")
        default: return ""
        }
    }

    func delete(_ r: Row) {
        var error: UnsafeMutablePointer<CChar>?
        let ok: Bool, done: String
        switch r {
        case .piece(let i):
            ok = sf_library_remove(app, i, &error)
            done = tr("Removed from the library", "已从曲库删除")
        case .folder(let i):
            ok = sf_folder_remove(app, i, &error)
            done = tr("Folder deleted", "已删除文件夹")
        }
        reload()
        if ok { say(done) } else { say(tr("Could not delete: ", "删除失败：") + Self.take(error), bad: true) }
    }

    func toggleLanguage() {
        let ok = Lang.set(!Lang.zh, home: home)
        chinese = Lang.zh
        listSounds()
        if ok { say(tr("Language: English", "界面语言：中文")) } else {
            say(tr("Could not save the language setting", "语言设置保存失败"), bad: true)
        }
    }

    // MARK: Official library

    /// Shows the list of the last time until the new one is there.
    func openOfficial() {
        browsing = true
        listOfficial()
        loadOfficial()
    }

    /// Closing the sheet stops what is still on its way.
    func leftOfficial() {
        listDownload?.stop()
        pieceDownload?.stop()
        takeKeys()
    }

    private func listOfficial() {
        official = (0..<sf_official_count(app)).compactMap { i in
            var s = SFOfficial()
            guard sf_official_item(app, i, &s) else { return nil }
            return OfficialPiece(
                id: String(cString: s.path), index: i, title: String(cString: s.title), composer: String(cString: s.composer),
                collection: String(cString: s.collection), license: String(cString: s.license),
                credit: String(cString: s.credit), level: Int(s.level), bytes: Int64(s.bytes),
                url: URL(string: String(cString: s.url)), piece: s.piece < 0 ? nil : Int(s.piece))
        }
    }

    var foundOfficial: [OfficialPiece] { official.filter { sf_official_matches(app, $0.index, officialQuery) } }

    func loadOfficial() {
        guard listDownload == nil, let url = URL(string: Self.take(sf_official_url())) else { return }
        officialProblem = nil
        officialLoading = true
        let d = SoundDownload(url)
        d.onDone = { [weak self] r in
            guard let self else { return }
            listDownload = nil
            officialLoading = false
            switch r {
            case .success(let file):
                var error: UnsafeMutablePointer<CChar>?
                if sf_official_receive(app, file.path, &error) { listOfficial() } else { officialProblem = Self.take(error) }
            case .failure(URLError.cancelled): break
            case .failure(let e): officialProblem = Self.why(e)
            }
        }
        listDownload = d
        d.start()
    }

    /// Opens it if it is in the library, otherwise downloads it, or stops doing so.
    func take(_ p: OfficialPiece) {
        if let i = p.piece {
            browsing = false
            return open(i)
        }
        if officialJob?.id == p.id { pieceDownload?.stop() }
        guard officialJob == nil, let url = p.url else { return }
        let d = SoundDownload(url)
        d.onProgress = { [weak self] n in self?.officialJob?.done = min(Double(n) / Double(p.bytes), 1) }
        d.onDone = { [weak self] r in
            guard let self else { return }
            pieceDownload = nil
            officialJob = nil
            switch r {
            case .success(let file): install(p.id, file)
            case .failure(URLError.cancelled): say(tr("Download stopped", "已停止下载"))
            case .failure(let e): say(tr("Download failed: ", "下载失败：") + Self.why(e), bad: true)
            }
        }
        pieceDownload = d
        officialJob = OfficialJob(id: p.id, done: 0)
        d.start()
    }

    private func install(_ id: String, _ file: URL) {
        // The list may have changed meanwhile
        let at = official.first { $0.id == id }?.index ?? official.count
        var error: UnsafeMutablePointer<CChar>?
        let i = Int(sf_official_install(app, at, file.path, &error))
        reload()
        listOfficial()
        guard i >= 0 else { return say(tr("Download failed: ", "下载失败：") + Self.take(error), bad: true) }
        reveal(i)
        let t = pieces[i].title
        say(tr("Downloaded “\(t)”. Tap it again to play", "已下载《\(t)》，再点一次开始演奏"))
    }

    /// The system's own words are in the language of the device, not in that of the app.
    private static func why(_ e: Error) -> String {
        switch (e as? URLError)?.code {
        case .notConnectedToInternet?, .cannotFindHost?, .cannotConnectToHost?, .dnsLookupFailed?, .timedOut?:
            return tr("cannot reach the server. Check the network", "连不上服务器，请检查网络")
        case .networkConnectionLost?: return tr("the connection broke off", "连接中断了")
        default: return e.localizedDescription
        }
    }

    // MARK: Piano sound

    private func listSounds() {
        sounds = (0..<sf_sound_count(app)).compactMap { i in
            var s = SFSound()
            guard sf_sound_item(app, i, &s) else { return nil }
            return Sound(id: i, name: String(cString: s.name), about: String(cString: s.about),
                         path: s.path.map { String(cString: $0) }, url: s.url.flatMap { URL(string: String(cString: $0)) },
                         bytes: Int64(s.bytes), ready: s.ready, current: s.current)
        }
    }

    /// Downloads the sound if necessary, changes to it and plays a few notes.
    func use(_ s: Sound) {
        guard soundJob == nil else { return }
        if s.ready { return load(s.path, id: s.id) { s.id } }
        guard let url = s.url else { return }
        let d = SoundDownload(url)
        d.onProgress = { [weak self] n in
            // Whole percents are enough
            let done = min((Double(n) / Double(s.bytes) * 100).rounded(.down) / 100, 1)
            if self?.soundJob?.done != done { self?.soundJob?.done = done }
        }
        d.onDone = { [weak self] r in
            guard let self else { return }
            download = nil
            soundJob = nil
            switch r {
            case .success(let file):
                var error: UnsafeMutablePointer<CChar>?
                let ok = sf_sound_install(app, s.id, file.path, &error)
                listSounds()
                if ok { use(sounds[s.id]) } else { say(tr("Download failed: ", "下载失败：") + Self.take(error), bad: true) }
            case .failure(URLError.cancelled): say(tr("Download stopped", "已停止下载"))
            case .failure(let e): say(tr("Download failed: ", "下载失败：") + e.localizedDescription, bad: true)
            }
        }
        download = d
        soundJob = SoundJob(id: s.id, done: 0)
        d.start()
    }

    func stopDownload() { download?.stop() }

    /// The file is copied only after the engine could read it.
    func importSound(_ url: URL) {
        guard soundJob == nil else { return }
        let scoped = url.startAccessingSecurityScopedResource()
        load(url.path, id: -1) { [app] in
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            var error: UnsafeMutablePointer<CChar>?
            let i = sf_sound_import(app, url.path, &error)
            guard i >= 0 else { throw EngineError(message: Self.take(error)) }
            return Int(i)
        } failed: {
            if scoped { url.stopAccessingSecurityScopedResource() }
        }
    }

    /// Reads a soundfont in the background, then changes to it. `place` tells its index.
    private func load(_ path: String?, id: Int, place: @escaping () throws -> Int, failed: @escaping () -> Void = {}) {
        soundJob = SoundJob(id: id, done: nil)
        DispatchQueue.global(qos: .userInitiated).async {
            var error: UnsafeMutablePointer<CChar>?, voice: OpaquePointer?
            if let path {
                // The file may still be in iCloud: the coordinator fetches it first
                var problem: NSError?
                NSFileCoordinator().coordinate(readingItemAt: URL(fileURLWithPath: path), options: .withoutChanges,
                                               error: &problem) {
                    voice = sf_voice_load($0.path, UInt32(AudioOutput.sampleRate), &error)
                }
            } else {
                voice = sf_voice_load(nil, UInt32(AudioOutput.sampleRate), &error)
            }
            let why = voice == nil ? Self.take(error) : ""
            DispatchQueue.main.async { [self] in
                soundJob = nil
                defer { listSounds() }
                guard let voice else {
                    failed()
                    return say(tr("Cannot use this sound: ", "这套音色用不了：") + why, bad: true)
                }
                do {
                    let i = try place()
                    var error: UnsafeMutablePointer<CChar>?
                    guard sf_sound_use(app, i, voice, &error) else { throw EngineError(message: Self.take(error)) }
                    listSounds()
                    say(tr("Sound: ", "音色：") + sounds[i].name)
                } catch {
                    say(tr("Cannot use this sound: ", "这套音色用不了：") + ((error as? EngineError)?.message ?? ""), bad: true)
                }
            }
        }
    }

    func delete(_ s: Sound) {
        guard soundJob == nil else { return }
        var error: UnsafeMutablePointer<CChar>?
        let ok = sf_sound_remove(app, s.id, &error)
        listSounds()
        guard ok else { return say(tr("Could not delete: ", "删除失败：") + Self.take(error), bad: true) }
        if s.current { use(sounds[0]) }
        say(tr("Sound deleted", "已删除音色"))
    }

    // MARK: Screens

    func open(_ i: Int) {
        guard pieces.indices.contains(i), sf_open(app, i) else { return }
        reveal(i)
        typing = [:]
        current = i
        opened += 1
        leave()
        play = PlayInfo(title: pieces[i].title, composer: pieces[i].composer)
        clock.pos = 0
        shownPos = -1
        reading = false
        screen = .play
        audio.measure()
        changed()
    }

    func openFree() {
        sf_open_free_play(app)
        leave()
        typing = [:]
        screen = .free
        audio.measure()
        changed()
    }

    func close() {
        sf_close(app)
        leave()
        typing = [:]
        screen = .library
        reading = false
        UIApplication.shared.isIdleTimerDisabled = false
    }

    /// The piece that was open is no longer what this device plays.
    private func leave() {
        started = false
        resumeLater = false
        scrubbing = false
        nowPlaying.clear()
    }

    /// Something happened outside the frame loop.
    func changed() {
        if inBackground { sf_update(app, CACurrentMediaTime(), audio.latency) } else if let wakeStage { wakeStage() } else { sf_update(app, CACurrentMediaTime(), 0) }
        // Right away, not with the next frame: two quick taps must both count
        publish()
    }

    /// Advances to the moment the next frame is seen. Returns whether more frames are needed.
    func advance(to host: Double) -> Bool {
        sf_update(app, host, audio.latency)
        publish()
        return sf_busy(app)
    }

    private func publish() {
        var s = SFPlayState()
        if sf_play_state(app, &s) {
            let p = PlayInfo(
                title: play.title, composer: play.composer, playing: s.playing, measure: Int(s.measure), measures: Int(s.measure_count),
                bpm: Int(s.bpm.rounded()), speed: Int((s.speed * 100).rounded()), window: s.window,
                muteRight: s.mute_right, muteLeft: s.mute_left, metronome: s.metronome, loop: Int(s.loop),
                loopStart: s.loop_start, loopEnd: s.loop_end, end: s.end)
            let turned = p.playing != play.playing
            if turned { keepAwake(p.playing) }
            if p != play { play = p }
            // The bar moves a few points per second at most; ten updates are plenty
            if abs(s.pos - shownPos) >= 0.1 || !s.playing && s.pos != shownPos {
                shownPos = s.pos
                clock.pos = s.pos
            }
            if p.playing { started = true }
            // When the system sets up its player, that takes the focus of a hardware keyboard away
            // from the app until the screen is touched (iOS 17). So with a keyboard this waits
            // until the app is left, by when the player is needed.
            if started, !scrubbing, nowPlaying.shown || !active || !hasKeyboard {
                nowPlaying.show(.init(title: p.title, composer: p.composer, length: p.end),
                                pos: s.pos, speed: s.speed, playing: p.playing)
            }
            if turned { rest() }
        }
        var r = SFReading()
        if reading, sf_reading(app, &r) {
            let n = ReadInfo(following: r.following, page: Int(r.page), pages: Int(r.page_count))
            if n != read { read = n }
        }
        var f = SFFreeState()
        if sf_free_state(app, &f) {
            let n = FreeInfo(base: Int(f.base), bpm: Int(f.bpm.rounded()), metronome: f.metronome,
                             sustain: f.sustain, hasNotes: f.note_count > 0)
            if n != free { free = n }
        }
    }

    /// Playing, or a score on the music stand.
    private func keepAwake(_ playing: Bool) { UIApplication.shared.isIdleTimerDisabled = playing || reading }

    // MARK: Reading

    func openReader() {
        guard screen == .play, !reading else { return }
        reading = true
        read = ReadInfo()
        keepAwake(play.playing)
    }

    func closeReader() {
        sf_read_close(app)
        reading = false
        keepAwake(play.playing)
        changed()
    }

    /// Breaks the piece into lines for a view of this size in pixels. Returns the pixels per staff space.
    func layoutReading(_ size: CGSize, scale: CGFloat) -> CGFloat {
        let usual = (sf_read_space(Float(size.width / scale)) * Float(scale)).rounded()
        let space = sf_read_layout(app, Float(size.width), Float(size.height), usual * Float(readZoom), readPaged)
        let real = Double(space / usual)
        if real != readSize { DispatchQueue.main.async { self.readSize = real } }
        return CGFloat(space)
    }

    func setZoom(_ z: Double) {
        let z = min(max(z, 0.5), 3)
        if z != readZoom { readZoom = z }
    }
    /// One step larger or smaller than it is now.
    func zoom(_ d: Int) { setZoom(readSize * pow(1.12, Double(d))) }
    func setPaged(_ on: Bool) { readPaged = on; sf_read_paged(app, on); changed() }
    /// A page or a screenful; `line` only moves the strip by one line.
    func turn(_ d: Int, line: Bool = false) { sf_read_turn(app, Int32(d), line); changed() }
    func toggleListening() {
        listening.toggle()
        sf_read_listen(app, listening)
        say(!listening ? tr("No longer following your playing", "已关闭跟谱")
            : devices.isEmpty ? tr("Will follow your playing once a MIDI keyboard is connected", "已打开跟谱，接上 MIDI 键盘就能用")
            : tr("Following your playing: start at the cursor, or tap where you start", "已打开跟谱：从游标处弹起，或点一下要弹的地方"))
        changed()
    }
    func followCursor() { sf_read_follow(app); changed() }
    /// In staff spaces from the top left.
    func tapSheet(_ p: CGPoint) { if sf_read_tap(app, Float(p.x), Float(p.y)) { changed() } }

    // MARK: Playback

    func setPlaying(_ on: Bool) {
        resumeLater = false
        if on, !audio.running { audio.start() }
        sf_play(app, on)
        changed()
    }
    func togglePlay() { setPlaying(!play.playing) }
    func step(_ measures: Int) { sf_step_measure(app, Int32(measures)); changed() }
    func toStart() { sf_seek(app, 0); changed() }
    func jump(toMeasure m: Int) { sf_seek_measure(app, Int64(m)); changed() }
    func setSpeed(_ percent: Int) { sf_set_speed(app, Double(percent) / 100); changed() }
    func toggleMute(left: Bool) { sf_set_mute(app, left, !(left ? play.muteLeft : play.muteRight)); changed() }
    func toggleLoop() { sf_toggle_loop(app); changed() }
    func toggleMetronome() { sf_set_metronome(app, !play.metronome); changed() }
    func setWindow(_ s: Double) { sf_set_window(app, s); changed() }
    func setVolume(_ v: Int) {
        sf_set_volume(app, Int32(v))
        volume = Int(sf_volume(app))
    }
    func beginScrub() { scrubbing = true; sf_scrub_begin(app); changed() }
    func scrub(to s: Double) { sf_scrub_to(app, s); changed() }
    func scrub(toX x: Float) { sf_scrub_to_x(app, x); changed() }
    func endScrub() { scrubbing = false; sf_scrub_end(app); changed() }

    // MARK: Playing by hand

    func press(_ midi: UInt8, velocity: UInt8) {
        sf_press(app, midi, velocity, CACurrentMediaTime())
        changed()
    }
    func release(_ midi: UInt8) {
        sf_release(app, midi, CACurrentMediaTime())
        changed()
    }
    func releaseAll() {
        typing = [:]
        sf_release_all(app, CACurrentMediaTime())
        changed()
    }
    func octave(_ d: Int) { sf_free_octave(app, Int32(d)); changed() }
    func toggleSustain() { sf_free_sustain(app, !free.sustain); changed() }
    func toggleFreeMetronome() { sf_free_metronome(app, !free.metronome, Double(free.bpm)); changed() }
    func setTempo(_ bpm: Int) { sf_free_metronome(app, free.metronome, Double(bpm)); changed() }
    func clearNotes() { sf_free_clear(app); changed() }

    // MARK: Computer keyboard

    enum Key: Equatable {
        case char(Character), up, down, left, right, pageUp, pageDown, home, end, enter, space, tab, escape, backspace
    }

    /// The same keys as in the terminal version. `code` identifies the physical key. Returns
    /// false for keys that mean nothing here.
    func keyDown(_ k: Key, code: Int) -> Bool {
        guard confirmDelete == nil, editing == nil, !choosingSound, !browsing else { return false }
        switch screen {
        case .library: return libraryKey(k)
        case .play: return reading && readKey(k) || playKey(k)
        case .free:
            if case .char(let c) = k, let u = c.unicodeScalars.first {
                let off = sf_typing_offset(u.value)
                guard off >= 0 else { return false }
                guard typing[code] == nil else { return true }
                let m = UInt8(min(free.base + Int(off), 108))
                typing[code] = m
                press(m, velocity: 88)
                return true
            }
            return freeKey(k)
        }
    }

    func keyUp(code: Int) {
        if let m = typing.removeValue(forKey: code) { release(m) }
    }

    private func libraryKey(_ k: Key) -> Bool {
        let rows = rows, n = max(rows.count, 1)
        let row = rows.indices.contains(selected) ? rows[selected] : nil
        switch k {
        case .up, .char("k"): select((selected + n - 1) % n)
        case .down, .char("j"): select((selected + 1) % n)
        case .pageUp: select(selected - 10)
        case .pageDown: select(selected + 10)
        case .home: select(0)
        case .end: select(n - 1)
        case .enter: if let row { open(row) }
        case .escape, .left:
            if !query.isEmpty { search("") } else if folder != nil { openFolder(nil) } else if !searching { return false }
            leaveSearch()
        case .char("/"): focusSearch()
        case .char("e"): editing = row
        case .char("n"): newFolder()
        case .char("f"): openFree()
        case .char("o"): openOfficial()
        case .char("i"): pickFiles()
        case .char("d"), .backspace: confirmDelete = row
        case .char("s"): choosingSound = true
        case .char("l"): toggleLanguage()
        default: return false
        }
        return true
    }

    private func playKey(_ k: Key) -> Bool {
        switch k {
        case .escape, .char("q"): close()
        case .space: togglePlay()
        case .left: step(-1)
        case .right: step(1)
        case .pageUp: step(-8)
        case .pageDown: step(8)
        case .home: toStart()
        case .up: setSpeed(play.speed + 5)
        case .down: setSpeed(play.speed - 5)
        case .char("1"): toggleMute(left: false)
        case .char("2"): toggleMute(left: true)
        case .char("l"): toggleLoop()
        case .char("m"): toggleMetronome()
        case .char("["): setWindow(play.window * 1.25)
        case .char("]"): setWindow(play.window / 1.25)
        case .char("f"): openReader()
        case .char("-"): setVolume(volume - 10)
        case .char("="), .char("+"): setVolume(volume + 10)
        default: return false
        }
        return true
    }

    /// What differs while reading: pedals that turn pages send arrows or page keys.
    private func readKey(_ k: Key) -> Bool {
        switch k {
        case .escape, .char("q"), .char("f"): closeReader()
        case .left, .pageUp: turn(-1)
        case .right, .pageDown: turn(1)
        case .up: turn(-1, line: true)
        case .down: turn(1, line: true)
        case .enter: followCursor()
        case .char("v"): setPaged(!readPaged)
        case .char("k"): toggleListening()
        case .char("["): zoom(-1)
        case .char("]"): zoom(1)
        case .char(","): step(-1)
        case .char("."): step(1)
        case .char("<"): setSpeed(play.speed - 5)
        case .char(">"): setSpeed(play.speed + 5)
        default: return false
        }
        return true
    }

    private func freeKey(_ k: Key) -> Bool {
        switch k {
        case .escape: close()
        case .left: octave(-1)
        case .right: octave(1)
        case .space: toggleSustain()
        case .tab: toggleFreeMetronome()
        case .pageUp: setTempo(free.bpm + 5)
        case .pageDown: setTempo(free.bpm - 5)
        case .backspace: clearNotes()
        case .up: setVolume(volume + 10)
        case .down: setVolume(volume - 10)
        default: return false
        }
        return true
    }
}
