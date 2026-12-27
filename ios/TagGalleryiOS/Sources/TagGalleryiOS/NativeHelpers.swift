import Foundation
import Photos
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

// UWAGA: zapis do Zdjęć wymaga kluczy NSPhotoLibraryAddUsageDescription
// (oraz NSFaceIDUsageDescription dla blokady) w Info.plist — dopisuje je main-agent.

enum PhotoSaver {
    static func requestAddOnly() async -> Bool {
        await withCheckedContinuation { continuation in
            PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
                continuation.resume(returning: status == .authorized || status == .limited)
            }
        }
    }

    static func saveImage(_ data: Data) async -> Bool {
        await withCheckedContinuation { continuation in
            PHPhotoLibrary.shared().performChanges({
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, data: data, options: nil)
            }, completionHandler: { success, _ in
                continuation.resume(returning: success)
            })
        }
    }

    static func saveVideo(fileURL: URL) async -> Bool {
        await withCheckedContinuation { continuation in
            PHPhotoLibrary.shared().performChanges({
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .video, fileURL: fileURL, options: nil)
            }, completionHandler: { success, _ in
                continuation.resume(returning: success)
            })
        }
    }
}
