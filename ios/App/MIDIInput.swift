import CoreMIDI
import StaveflowCore

/// Every connected MIDI keyboard, with hot plugging. Notes go straight to the engine from the
/// MIDI thread.
final class MIDIInput {
    /// Called on the main thread with the names of the keyboards; `lost` if one was unplugged.
    var onChange: (_ names: [String], _ lost: Bool) -> Void = { _, _ in }
    /// Called on the main thread after messages arrived.
    var onMessage: () -> Void = {}

    private var client = MIDIClientRef()
    private var port = MIDIPortRef()
    private var sources: [MIDIEndpointRef: String] = [:]

    /// `midi` must stay alive as long as this object.
    init(midi: OpaquePointer) {
        MIDIClientCreateWithBlock("Staveflow" as CFString, &client) { [weak self] note in
            guard note.pointee.messageID == .msgSetupChanged else { return }
            DispatchQueue.main.async { self?.scan() }
        }
        MIDIInputPortCreateWithProtocol(client, "Input" as CFString, ._1_0, &port) { [weak self] list, _ in
            // Length in words of each Universal MIDI Packet type
            let size = (1, 1, 1, 2, 2, 4, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4)
            for packet in list.unsafeSequence() {
                var skip = 0
                for word in packet.words() {
                    if skip > 0 {
                        skip -= 1
                        continue
                    }
                    let type = Int(word >> 28)
                    skip = withUnsafeBytes(of: size) { $0.bindMemory(to: Int.self)[type] } - 1
                    guard type == 2 else { continue } // MIDI 1.0 channel message
                    var b = (UInt8(truncatingIfNeeded: word >> 16), UInt8(truncatingIfNeeded: word >> 8),
                             UInt8(truncatingIfNeeded: word))
                    withUnsafeBytes(of: &b) {
                        sf_midi_message(midi, $0.bindMemory(to: UInt8.self).baseAddress, 3)
                    }
                }
            }
            DispatchQueue.main.async { self?.onMessage() }
        }
    }

    deinit { MIDIClientDispose(client) }

    func scan() {
        var now: [MIDIEndpointRef: String] = [:]
        for i in 0..<MIDIGetNumberOfSources() {
            let s = MIDIGetSource(i)
            var offline: Int32 = 0
            MIDIObjectGetIntegerProperty(s, kMIDIPropertyOffline, &offline)
            guard s != 0, offline == 0 else { continue }
            var name: Unmanaged<CFString>?
            MIDIObjectGetStringProperty(s, kMIDIPropertyDisplayName, &name)
            now[s] = name?.takeRetainedValue() as String? ?? "MIDI"
        }
        guard now != sources else { return }
        let lost = sources.keys.contains { now[$0] == nil }
        for s in now.keys where sources[s] == nil { MIDIPortConnectSource(port, s, nil) }
        sources = now
        onChange(now.values.sorted(), lost)
    }
}
