import Foundation

/// Where scores and settings are kept.
///
/// - Installed normally or with TrollStore, the app has a container: use Documents, which also
///   shows up in the Files app.
/// - Installed from a .deb it runs without one. Then the folder of the command line version is
///   used, so both share a library. On roothide that folder is inside the jailbreak root, which
///   the `.jbroot` link next to the executable points to (see src/jbroot.rs).
enum Storage {
    static func home() -> String {
        let fm = FileManager.default
        var places: [URL] = []
        if ProcessInfo.processInfo.environment["STAVEFLOW_HOME"] == nil,
           NSHomeDirectory().contains("/Containers/Data/") {
            places.append(fm.urls(for: .documentDirectory, in: .userDomainMask)[0])
        } else {
            places.append(contentsOf: shared(bundle: Bundle.main.bundleURL, home: NSHomeDirectory(),
                                             custom: ProcessInfo.processInfo.environment["STAVEFLOW_HOME"]))
        }
        places.append(fm.temporaryDirectory)
        for p in places {
            let scores = p.appendingPathComponent("scores")
            if (try? fm.createDirectory(at: scores, withIntermediateDirectories: true)) != nil,
               fm.isWritableFile(atPath: scores.path) {
                return p.path
            }
        }
        return places[0].path
    }

    static func shared(bundle: URL, home: String, custom: String?) -> [URL] {
        if let custom { return [URL(fileURLWithPath: custom)] }
        let own = "Library/Application Support/staveflow"
        let link = bundle.appendingPathComponent(".jbroot")
        // Only a link that really leads somewhere counts
        if FileManager.default.fileExists(atPath: link.path) {
            let root = link.resolvingSymlinksInPath()
            return [root.appendingPathComponent("var/mobile").appendingPathComponent(own)]
        }
        return [URL(fileURLWithPath: home).appendingPathComponent(own)]
    }
}
