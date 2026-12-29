// cthux-brief: talks to Apple's on-device model for rlyehd.
//   cthux-brief check                      -> {"available":true} or {"available":false,"problem":"..."}
//   cthux-brief about "<instructions>"     -> material on stdin;
//                                             {"name":..,"about":..} or {"error":"too_long"|"failed","message":..}
// It prints one JSON line and always exits 0. The instructions live in
// rlyehd (writer/mod.rs); only the guides for the two fields live here.
import Foundation
import FoundationModels

@Generable struct About {
  @Guide(description: "Short name of the topic, at most 5 words") var name: String
  @Guide(description: "What has to be built or fixed and why, in one sentence of at most 25 words") var about: String
}

func out(_ o: [String: Any]) {
  let data = try! JSONSerialization.data(withJSONObject: o, options: [.sortedKeys])
  print(String(decoding: data, as: UTF8.self))
}

func problem(_ reason: SystemLanguageModel.Availability.UnavailableReason) -> String {
  switch reason {
  case .appleIntelligenceNotEnabled: return "Turn on Apple Intelligence in System Settings."
  case .deviceNotEligible: return "This Mac doesn't support Apple Intelligence."
  case .modelNotReady: return "Apple Intelligence is still getting ready."
  @unknown default: return "Apple Intelligence is still getting ready."
  }
}

@main struct Main {
  static func main() async {
    let args = CommandLine.arguments.dropFirst()
    let model = SystemLanguageModel.default
    switch model.availability {
    case .available: break
    case .unavailable(let reason):
      if args.first == "check" { out(["available": false, "problem": problem(reason)]) }
      else { out(["error": "failed", "message": problem(reason)]) }
      return
    }
    if args.first != "about" {
      out(["available": true])
      return
    }
    let instructions = args.dropFirst().first ?? ""
    let text = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
    do {
      let session = LanguageModelSession(instructions: instructions)
      let r = try await session.respond(to: text, generating: About.self, options: GenerationOptions(temperature: 0)).content
      out(["name": r.name, "about": r.about])
    } catch let e as LanguageModelSession.GenerationError {
      if case .exceededContextWindowSize = e { out(["error": "too_long"]) }
      else { out(["error": "failed", "message": "\(e)"]) }
    } catch {
      out(["error": "failed", "message": "\(error)"])
    }
  }
}
