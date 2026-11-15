import Foundation
import FoundationModels

/// Runs one prompt on the on-device model. Blocks the calling thread.
/// Returns a malloc'd UTF-8 string (caller frees); `*ok` is false when it holds an error message.
@_cdecl("ai_generate")
public func ai_generate(
    _ instructions: UnsafePointer<CChar>, _ prompt: UnsafePointer<CChar>,
    _ ok: UnsafeMutablePointer<Bool>
) -> UnsafeMutablePointer<CChar> {
    let instructions = String(cString: instructions)
    let prompt = String(cString: prompt)
    let model = SystemLanguageModel.default
    guard case .available = model.availability else {
        ok.pointee = false
        return strdup("Apple Intelligence model unavailable: \(model.availability)")!
    }
    nonisolated(unsafe) var result: Result<String, Error> = .success("")
    let done = DispatchSemaphore(value: 0)
    Task.detached {
        do {
            let session = LanguageModelSession(model: model, instructions: instructions)
            result = .success(try await session.respond(to: prompt).content)
        } catch {
            result = .failure(error)
        }
        done.signal()
    }
    done.wait()
    switch result {
    case .success(let text):
        ok.pointee = true
        return strdup(text)!
    case .failure(let error):
        ok.pointee = false
        return strdup("Apple Intelligence error: \(error)")!
    }
}

@_cdecl("ai_free")
public func ai_free(_ p: UnsafeMutablePointer<CChar>) { free(p) }
