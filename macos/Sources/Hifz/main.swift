import Foundation
#if os(macOS)
import AppKit
#endif
import HifzCore
import HifzAudio
import Tilawa

@MainActor
final class Recitation {
    private enum Recording {
        case idle
        case preparing
        case listening(MeteredMicrophone)
        case finishing
    }

    private var recording = Recording.idle
    private var engine: Tilawa?
    private let assets: URL

    init(assets: URL) { self.assets = assets }


    func start(_ passage: Passage) {
        guard case .idle = recording else { return }
        recording = .preparing
        Task { await listen(passage) }
    }

    private func listen(_ passage: Passage) async {
        do {
            if engine == nil {
                send(#"{"type":"loading"}"#)
                engine = try await loadEngine(assets: assets)
                send(#"{"type":"starting"}"#)
            }
            guard let engine, case .preparing = recording else { return finish() }
            let session = try await engine.startMemorization(passage, policy: practicePolicy)
            defer { session.dispose() }
            guard case .preparing = recording else { return finish() }
            let events = session.events
            let mic = try await MeteredMicrophone.start(session) { [weak self, id = session.id] rms in
                Task { @MainActor in
                    guard let self, case .listening(let active) = self.recording, active.sessionID == id else { return }
                    self.send(#"{"type":"level","rms":\#(rms)}"#)
                }
            }
            guard case .preparing = recording else {
                _ = try await mic.stop()
                return finish()
            }
            recording = .listening(mic)
            send(#"{"type":"listening"}"#)
            for try await event in events { send(event.json) }
            finish()
        } catch let error as TilawaError where error.reason == "denied" {
            recording = .idle
            send(#"{"type":"denied"}"#)
        } catch {
            recording = .idle
            NSLog("Hifz recitation failed: %@", error.localizedDescription)
            send(#"{"type":"failed"}"#)
        }
    }

    private func finish() {
        recording = .idle
        send(#"{"type":"finished"}"#)
    }

    func stop() {
        switch recording {
        case .idle, .finishing: return
        case .preparing: recording = .finishing
        case .listening(let mic):
            recording = .finishing
            // The stream delivers the remaining evidence before the reader enters review.
            Task { _ = try? await mic.stop() }
        }
    }

    private func send(_ json: String) { json.withCString { hifz_event($0) } }
}

guard let resources = Bundle.main.resourceURL else { exit(1) }
let offline = resources.appendingPathComponent("book/offline", isDirectory: true)
let recitation = MainActor.assumeIsolated { Recitation(assets: offline) }
let defaults = UserDefaults.standard
defaults.register(defaults: ["page": 1, "surah": 1, "ayah": 1])
let page = defaults.integer(forKey: "page")
let surah = defaults.integer(forKey: "surah")
let callbacks = HifzHost(
    save: { page, surah, ayah in
        UserDefaults.standard.set(Int(page), forKey: "page")
        UserDefaults.standard.set(Int(surah), forKey: "surah")
        UserDefaults.standard.set(Int(ayah), forKey: "ayah")
    },
    begin: { surah, first, last in
        let passage = Passage(surah: Int(surah), fromAyah: Int(first), toAyah: Int(last))
        MainActor.assumeIsolated { recitation.start(passage) }
    },
    stop: { MainActor.assumeIsolated { recitation.stop() } }
)
if !hifz_run(callbacks, (1...604).contains(page) ? UInt16(page) : 1,
             (1...114).contains(surah) ? UInt8(surah) : 1, UInt16(exactly: defaults.integer(forKey: "ayah")) ?? 1) {
    #if os(macOS)
    let alert = NSAlert()
    alert.messageText = "Hifz couldn’t open the Mushaf. · تعذّر فتح المصحف."
    alert.informativeText = "Reinstall Hifz to restore the pages. · أعد تثبيت حفظ لاستعادة الصفحات."
    alert.runModal()
    #endif
    exit(1)
}
