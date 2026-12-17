import AVFoundation
import HifzAudio
import Tilawa

// A build-time check using the same 16 kHz Yā-Sīn recording as the Android test.
enum Failure: Error {
    case invalidClip, missingModels, noMatch, falseSkip, missedSkip
}

let assets = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let wav = try AVAudioFile(forReading: URL(fileURLWithPath: CommandLine.arguments[2]))
guard wav.processingFormat.sampleRate == 16000,
      let buffer = AVAudioPCMBuffer(pcmFormat: wav.processingFormat,
                                   frameCapacity: AVAudioFrameCount(wav.length))
else { throw Failure.invalidClip }
try wav.read(into: buffer)
guard let samples = buffer.floatChannelData?.pointee, buffer.frameLength > 159 * 1600
else { throw Failure.invalidClip }
let clip = Array(UnsafeBufferPointer(start: samples, count: Int(buffer.frameLength)))
let engine = try await loadEngine(assets: assets)

// SDK 2.5.1 can silently disable the verifier and only exposes the listener in ModelInfo.
func field(_ value: Any, _ key: String) throws -> Any {
    guard let child = Mirror(reflecting: value).children.first(where: { $0.label == key })
    else { throw Failure.missingModels }
    return child.value
}
let models = try field(field(engine, "engine"), "models")
guard Mirror(reflecting: models).children.count == 2 else { throw Failure.missingModels }

func recite(_ audio: [Float]) async throws -> [TilawaEvent] {
    let session = try await engine.startMemorization(
        Passage(surah: 36, fromAyah: 1, toAyah: 12), policy: practicePolicy)
    defer { session.dispose() }
    let events = session.events
    for i in stride(from: 0, to: audio.count, by: 1600) {
        session.pushAudio(Array(audio[i..<min(i+1600, audio.count)]), sampleRate: 16000)
    }
    _ = try await session.end()
    return try await events.reduce(into: []) { $0.append($1) }
}

func skipped(_ event: TilawaEvent) -> Bool {
    guard case .checker(let mark) = event else { return false }
    return mark.location.ayah == 3 && mark.location.word == 1 &&
        mark.errorClass.rawValue == "skipped_passage" &&
        (mark.state.rawValue == "confirmed" || (mark.state.rawValue == "suspected" && mark.due == true))
}

let clean = try await recite(clip)
guard clean.contains(where: { event in
    guard case .position(let position) = event else { return false }
    return position.state.rawValue == "locked" && position.observed.first?.word.ayah == 5
}) else { throw Failure.noMatch }
guard !clean.contains(where: skipped) else { throw Failure.falseSkip }
let cut = try await recite(Array(clip.prefix(98*1600) + clip.dropFirst(159*1600)))
guard cut.contains(where: skipped) else { throw Failure.missedSkip }
await engine.dispose()
print("Both models loaded. Yā-Sīn aligned through ayah 5 and the omitted ayah 3 was detected.")
