import Foundation
import Tilawa

public let practicePolicy = SessionPolicy(confirm: .nextWord, pronunciation: .all)

public func loadEngine(
    assets: URL,
    progress: (@Sendable (LoadProgress) -> Void)? = nil
) async throws -> Tilawa {
    var options = TilawaOptions(tier: .full, telemetry: false, onProgress: progress)
    // The v3 listener loads the default v5 word verifier. Both models and the
    // reference use the SDK's versioned cache layout in the signed resources.
    options.models = "v3"
    options.cacheDirectory = assets
    options.assetBase = assets
    return try await Tilawa.create(options)
}
