import MediaPlayer
import UIKit

/// Shows the piece in the system's player (lock screen, Control Center, Dynamic Island) and takes
/// the commands from there, from headphones and from the car. Main thread only.
final class NowPlaying {
    struct Track: Equatable {
        var title = "", composer = ""
        var length = 0.0
    }
    enum Command: Equatable { case play, pause, toggle, next, previous, seek(Double) }

    /// Returns whether it worked.
    var onCommand: (Command) -> Bool = { _ in false }

    /// Whether the system knows of a piece.
    var shown: Bool { track != nil }

    private var track: Track?
    private var rate = 0.0, speed = 1.0
    /// What the system was told last, and when; it counts on from there by itself.
    private var said = (pos: 0.0, at: 0.0)
    private var targets: [(MPRemoteCommand, Any)] = []

    private static let cover = UIImage(named: "Cover.png").map { i in
        MPMediaItemArtwork(boundsSize: i.size) { _ in i }
    }

    deinit { clear() }

    /// `speed` is relative to what is written in the score, and so are `pos` and `length`. May be
    /// called for every frame: the system only hears of what it cannot work out itself.
    func show(_ t: Track, pos: Double, speed s: Double, playing: Bool) {
        let now = CACurrentMediaTime(), r = playing ? s : 0
        let expected = min(said.pos + (now - said.at) * rate, t.length)
        if t == track, r == rate, s == speed, abs(pos - expected) < 0.5 { return }
        if track == nil { listen() }
        (track, rate, speed, said) = (t, r, s, (pos, now))
        var info: [String: Any] = [
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
            MPMediaItemPropertyTitle: t.title,
            MPMediaItemPropertyPlaybackDuration: t.length,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: pos,
            MPNowPlayingInfoPropertyPlaybackRate: r,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: s,
        ]
        if !t.composer.isEmpty { info[MPMediaItemPropertyArtist] = t.composer }
        info[MPMediaItemPropertyArtwork] = Self.cover
        let c = MPNowPlayingInfoCenter.default()
        c.nowPlayingInfo = info
        c.playbackState = playing ? .playing : .paused
    }

    func clear() {
        guard track != nil else { return }
        track = nil
        for (c, t) in targets { c.removeTarget(t) }
        targets = []
        let c = MPNowPlayingInfoCenter.default()
        c.nowPlayingInfo = nil
        c.playbackState = .stopped
    }

    private func listen() {
        let c = MPRemoteCommandCenter.shared()
        func on(_ k: MPRemoteCommand, _ make: @escaping (MPRemoteCommandEvent) -> Command?) {
            targets.append((k, k.addTarget { [weak self] e in
                let run = { () -> MPRemoteCommandHandlerStatus in
                    guard let self, let k = make(e) else { return .commandFailed }
                    return self.onCommand(k) ? .success : .commandFailed
                }
                return Thread.isMainThread ? run() : DispatchQueue.main.sync(execute: run)
            }))
        }
        on(c.playCommand) { _ in .play }
        on(c.pauseCommand) { _ in .pause }
        on(c.togglePlayPauseCommand) { _ in .toggle }
        on(c.nextTrackCommand) { _ in .next }
        on(c.previousTrackCommand) { _ in .previous }
        on(c.changePlaybackPositionCommand) { ($0 as? MPChangePlaybackPositionCommandEvent).map { .seek($0.positionTime) } }
    }
}
