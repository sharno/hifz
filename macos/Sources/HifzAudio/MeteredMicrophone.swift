// Adapted from Tilawa Swift 2.5.1 Microphone.swift, copyright (c) 2026 yazinsai.
// MIT license in src/main/assets/notices/tilawa-LICENSE.
import AVFoundation
import Accelerate
import Tilawa

/// Meter the input on the same tap that feeds Tilawa. Serialize engine changes
/// so a restart after an interruption or route change cannot race stop().
public final class MeteredMicrophone: @unchecked Sendable {
    public var sessionID: String { session.id }
    private let level: @Sendable (Float) -> Void
    private let session: TilawaSession
    private let engine = AVAudioEngine()
    private let queue = DispatchQueue(label: "dev.tilawa.microphone")
    // On `queue` once started.
    private var observers: [NSObjectProtocol] = []
    private var closed = false

    private init(_ session: TilawaSession, level: @escaping @Sendable (Float) -> Void) {
        self.session = session
        self.level = level
    }

    public static func start(_ session: TilawaSession, level: @escaping @Sendable (Float) -> Void) async throws -> MeteredMicrophone {
        guard await permitted() else {
            throw TilawaError(name: "MicrophoneError", message: "Microphone access was denied", reason: "denied")
        }
        let mic = MeteredMicrophone(session, level: level)
        do {
            #if os(iOS)
            let audio = AVAudioSession.sharedInstance()
            // `measurement` turns off the voice processing (AGC, noise suppression) the models weren't trained with.
            try audio.setCategory(.playAndRecord, mode: .measurement, options: [.defaultToSpeaker])
            try audio.setActive(true)
            mic.observers.append(NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: audio, queue: nil) { [weak mic] note in
                let info = note.userInfo ?? [:]
                let ended = (info[AVAudioSessionInterruptionTypeKey] as? UInt) == AVAudioSession.InterruptionType.ended.rawValue
                let resume = AVAudioSession.InterruptionOptions(rawValue: info[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0).contains(.shouldResume)
                if ended && resume { mic?.restart() }
            })
            #endif
            mic.observers.append(NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: mic.engine, queue: nil) { [weak mic] _ in
                mic?.restart()
            })
            try mic.queue.sync { try mic.run() }
        } catch {
            mic.close()
            throw error as? TilawaError ?? TilawaError(name: "MicrophoneError", message: error.localizedDescription, reason: "unavailable")
        }
        return mic
    }

    /// Stops the microphone, then ends the session and returns the events its drain produced. Idempotent.
    public func stop() async throws -> [TilawaEvent] {
        close()
        return try await session.end()
    }

    private func run() throws {
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            throw TilawaError(name: "MicrophoneError", message: "No audio input", reason: "unavailable")
        }
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { [session, level] buffer, _ in
            if let channels = buffer.floatChannelData, buffer.frameLength > 0 {
                var rms: Float = 0
                vDSP_rmsqv(channels[0], vDSP_Stride(buffer.stride), &rms, vDSP_Length(buffer.frameLength))
                if rms.isFinite { level(rms) }
            }
            session.pushAudio(buffer)
        }
        engine.prepare()
        try engine.start()
    }

    /// After an interruption or a route change, which stop the engine and can change the input format. Not once closed.
    private func restart() {
        queue.async { [weak self] in
            guard let self, !closed else { return }
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
            try? run()
        }
    }

    private func close() {
        queue.sync {
            guard !closed else { return }
            teardown()
        }
    }

    /// Without `stop()`, the observers and the tap go with the microphone. Nothing else can hold it here, so no queue.
    deinit {
        if !closed { teardown() }
    }

    private func teardown() {
        closed = true
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    private static func permitted() async -> Bool {
        #if os(iOS)
        await withCheckedContinuation { k in AVAudioSession.sharedInstance().requestRecordPermission { k.resume(returning: $0) } }
        #else
        await AVCaptureDevice.requestAccess(for: .audio)
        #endif
    }
}
