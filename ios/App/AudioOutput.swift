import AVFoundation
import StaveflowCore

/// Plays what the engine renders. The render callback is the clock of the whole app.
final class AudioOutput {
    static let sampleRate = 48000.0

    /// Playback has to stop: a call came in or the headphones were unplugged. The argument
    /// tells whether it may continue by itself later.
    var onInterrupt: (Bool) -> Void = { _ in }
    var onResume: () -> Void = {}
    var onError: (String) -> Void = { _ in }
    /// Time from the audio clock to the ear.
    private(set) var latency = 0.0
    private(set) var running = false

    private let render: OpaquePointer
    private var engine = AVAudioEngine()
    private var wanted = false

    /// `render` must stay alive as long as this object.
    init(render: OpaquePointer) {
        self.render = render
        let c = NotificationCenter.default
        c.addObserver(self, selector: #selector(interrupted), name: AVAudioSession.interruptionNotification, object: nil)
        c.addObserver(self, selector: #selector(rerouted), name: AVAudioSession.routeChangeNotification, object: nil)
        c.addObserver(self, selector: #selector(reset), name: AVAudioSession.mediaServicesWereResetNotification, object: nil)
        c.addObserver(self, selector: #selector(reconfigured), name: .AVAudioEngineConfigurationChange, object: nil)
    }

    func start() {
        wanted = true
        let s = AVAudioSession.sharedInstance()
        do {
            // .playback keeps sounding with the silent switch on
            try s.setCategory(.playback, mode: .default)
            try? s.setPreferredSampleRate(Self.sampleRate)
            try? s.setPreferredIOBufferDuration(0.005)
            try s.setActive(true)
            if engine.attachedNodes.allSatisfy({ !($0 is AVAudioSourceNode) }) { connect() }
            if !engine.isRunning { try engine.start() }
            running = true
        } catch {
            running = false
            onError(error.localizedDescription)
        }
        measure()
    }

    /// Silence, while this stays the app that the system's player belongs to.
    func pause() {
        wanted = false
        running = false
        engine.pause()
    }

    func stop() {
        wanted = false
        running = false
        engine.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func measure() {
        latency = min(max(AVAudioSession.sharedInstance().outputLatency, 0), 1)
    }

    private func connect() {
        // The mixer converts if the hardware runs at another rate
        let format = AVAudioFormat(standardFormatWithSampleRate: Self.sampleRate, channels: 2)!
        var base = mach_timebase_info_data_t()
        mach_timebase_info(&base)
        let seconds = Double(base.numer) / Double(base.denom) / 1e9
        let render = render
        // Runs on the audio thread: only plain values are captured
        let node = AVAudioSourceNode(format: format) { _, time, frames, list in
            let t = time.pointee
            let host = t.mFlags.contains(.hostTimeValid) ? t.mHostTime : mach_absolute_time()
            let b = UnsafeMutableAudioBufferListPointer(list)
            guard let left = b[0].mData?.assumingMemoryBound(to: Float.self) else { return noErr }
            let right = b.count > 1 ? b[1].mData?.assumingMemoryBound(to: Float.self) : nil
            sf_render(render, Double(host) * seconds, left, right, frames)
            return noErr
        }
        engine.attach(node)
        engine.connect(node, to: engine.mainMixerNode, format: format)
    }

    // MARK: Notifications, which may arrive on any thread

    @objc private func interrupted(_ n: Notification) {
        let type = (n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
        let options = AVAudioSession.InterruptionOptions(
            rawValue: n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        // Told late, when the app wakes up again: by then a command from the lock screen may have
        // started the sound
        if n.userInfo?[AVAudioSessionInterruptionReasonKey] as? UInt
            == AVAudioSession.InterruptionReason.appWasSuspended.rawValue { return }
        DispatchQueue.main.async { [self] in
            if type == .began {
                running = false
                onInterrupt(true)
            } else {
                if wanted { start() }
                if options.contains(.shouldResume) { onResume() }
            }
        }
    }

    @objc private func rerouted(_ n: Notification) {
        let reason = (n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt).flatMap(AVAudioSession.RouteChangeReason.init)
        DispatchQueue.main.async { [self] in
            if reason == .oldDeviceUnavailable { onInterrupt(false) }
            measure()
        }
    }

    @objc private func reconfigured(_ n: Notification) {
        DispatchQueue.main.async { [self] in
            guard n.object as? AVAudioEngine === engine, wanted else { return }
            start()
        }
    }

    @objc private func reset() {
        DispatchQueue.main.async { [self] in
            onInterrupt(false)
            engine = AVAudioEngine()
            if wanted { start() }
        }
    }
}
