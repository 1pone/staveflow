import Foundation
import StaveflowCore

/// Interface language, shared with the engine and remembered next to the scores.
enum Lang {
    private(set) static var zh = false

    static func start(home: String) {
        let saved = sf_language_load(home)
        zh = saved < 0 ? Locale.preferredLanguages.first?.hasPrefix("zh") ?? false : saved == 1
        sf_language_set(zh)
    }

    @discardableResult
    static func set(_ chinese: Bool, home: String) -> Bool {
        zh = chinese
        sf_language_set(chinese)
        return sf_language_save(home)
    }
}

func tr(_ en: String, _ zh: String) -> String { Lang.zh ? zh : en }

func mmss(_ s: Double) -> String { String(format: "%d:%02d", Int(s) / 60, Int(s) % 60) }
